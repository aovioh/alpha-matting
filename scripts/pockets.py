"""Review enclosed matte-colored components and revise only the explicitly selected ones."""
from __future__ import annotations
import argparse
import json
import os
from pathlib import Path
import shutil
import sys
import time

from bootstrap import activate_paths, entrypoint
if __name__ == '__main__':
    entrypoint('layered')
else:
    activate_paths()

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as nd
import extract
import workflow as flow
from layers import background_topology, immutable_evidence_link
from workspace import digest, inside_run


def current(run, revision):
    source, run, marker = flow.owned(run)
    state = flow.read(run/flow.STATE)
    if state['revision'] != revision:
        raise ValueError('Stale pocket revision. Open the current candidate and its numbered board.')
    folder = inside_run(run, Path(revision))
    report = flow.read(folder/'pipeline_report.json')
    if (report['source_sha256'] != marker['source_sha256'] or
            report['candidate_sha256'] != digest(folder/'subject.png')):
        raise ValueError('Source or candidate differs from its rendered report.')
    return source, run, folder, report


def list_pockets(run, revision):
    source, run, folder, report = current(run, revision)
    plan = flow.read(folder/'plan.json')
    rgb, original_alpha, _ = extract.read_image(source)
    with Image.open(folder/'subject.png') as candidate:
        alpha = np.asarray(candidate.getchannel('A'))
    _, _, pockets = background_topology(rgb, original_alpha, plan)
    labels, count = nd.label(pockets)
    areas = np.bincount(labels.ravel(), minlength=count+1)
    retained = np.bincount(labels[alpha>0], minlength=count+1)
    eligible = np.flatnonzero((areas>=4) & (retained>0))
    eligible = eligible[eligible!=0]
    chosen = sorted(eligible, key=lambda i:(-int(retained[i]),int(i)))[:20]
    boxes = nd.find_objects(labels)
    # Reserve 255 for every other enclosed component, including small/omitted ones.
    lookup = np.full(count+1, 255, dtype=np.uint8)
    lookup[0] = 0
    entries = []
    for number, component in enumerate(chosen, 1):
        lookup[component] = number
        y,x = boxes[component-1]
        entries.append({'id':number, 'box':[x.start,y.start,x.stop,y.stop],
                        'pixels':int(areas[component]), 'retained_pixels':int(retained[component])})
    ids = lookup[labels]
    labels_path = folder/'pocket_ids.png'
    Image.fromarray(ids).save(labels_path,compress_level=1)
    # Preserve source context at left; numbered local crops disambiguate tiny nearby holes.
    src = Image.fromarray(rgb)
    overview = src.copy()
    overview.thumbnail((760,1000))
    tile_w,tile_h = 135,106
    board = Image.new('RGB',(overview.width+tile_w*3,max(overview.height,32+((len(entries)+2)//3)*tile_h)), '#dadfe3')
    board.paste(overview)
    draw = ImageDraw.Draw(board)
    sx,sy = overview.width/src.width,overview.height/src.height
    for i,entry in enumerate(entries):
        n = entry['id']
        x0,y0,x1,y1 = entry['box']
        x,y = (x0+x1)*sx/2,(y0+y1)*sy/2
        draw.rectangle((x0*sx,y0*sy,x1*sx,y1*sy),outline='yellow')
        draw.text((x,y),str(n),fill='yellow',stroke_width=2,stroke_fill='black')
        box = (max(0,x0-6),max(0,y0-6),min(src.width,x1+6),min(src.height,y1+6))
        left,top,right,bottom = box
        crop = np.array(src.crop(box))
        m = ids[top:bottom,left:right]==n
        outline = nd.binary_dilation(m) & ~m
        crop[outline] = (255,235,0)
        tile = Image.fromarray(crop)
        tile.thumbnail((tile_w-4,tile_h-18))
        bx,by = overview.width+(i%3)*tile_w,32+(i//3)*tile_h
        draw.text((bx,by),f'#{n}',fill='black')
        board.paste(tile,(bx,by+15))
    draw.text((overview.width+4,4),'Possible holes: select by source intent',fill='black')
    board_path = folder/'pocket_board.png'
    board.save(board_path,compress_level=1)
    manifest = {'source_sha256':report['source_sha256'],'candidate_sha256':report['candidate_sha256'],
                'revision':revision,'background':plan['background'],'ids_sha256':digest(labels_path),
                'board_sha256':digest(board_path),'entries':entries}
    flow.write(folder/'pocket_index.json',manifest)
    return {'board':str(board_path),'revision':revision,'pockets':entries,'omitted':len(eligible)-len(entries),
            'next':'Inspect the numbered source and candidate. Keep ambiguous IDs unchanged.'}


def apply_component(local, observed, original_alpha, mask, bg, other):
    """Remove the confirmed interior. Only unmix a 2 px boundary when the local pigment explains it."""
    before = local.copy()
    band = nd.binary_dilation(mask,iterations=2)
    if np.any((original_alpha>0)&(original_alpha<255)&band):
        raise ValueError('Existing partial source alpha in the pocket band; use the aligned flattened source.')
    signal = observed.astype(np.float32)-bg
    magnitude = np.max(np.abs(signal),axis=2)
    inner = nd.binary_erosion(mask) | (mask & (magnitude<=1))
    local[inner] = 0
    # Stable pigment on the object side estimates which intermediate pixels are genuine antialiasing.
    rim = nd.binary_dilation(band,iterations=2) & ~band & ~other & (magnitude>24) & (local[...,3]>=245)
    if rim.any():
        nearest = nd.distance_transform_edt(~rim,return_distances=False,return_indices=True)
        pigment = signal[tuple(nearest)]
        a = np.clip((signal*pigment).sum(2)/np.maximum((pigment*pigment).sum(2),1),0,1)
        fit = np.max(np.abs(signal-a[...,None]*pigment),axis=2)
        reduced = np.rint(a*255).astype(np.uint8)
        adjust = band & ~inner & ~other & (fit<=4) & (reduced<local[...,3])
        selected = reduced[adjust].astype(np.float32)[:,None]/255
        local[adjust,:3] = np.rint(np.clip(bg+signal[adjust]/np.maximum(selected,1/255),0,255)).astype(np.uint8)
        local[adjust,3] = reduced[adjust]
        local[adjust & (local[...,3]==0)] = 0
    return np.any(before!=local,axis=2)


def replay(source,run,revision,plan,*,new_fix_only=False):
    folder = inside_run(run,Path(revision))
    report = flow.read(folder/'pipeline_report.json')
    if report['errors']:
        raise ValueError('Resolve existing numerical errors before pocket patching.')
    rgb, old_alpha, _ = extract.read_image(source)
    bg = np.asarray(plan['background']['rgb'],dtype=np.float32)
    with Image.open(folder/'subject.png') as im:
        rgba = np.array(im.convert('RGBA'))
    protected = np.zeros(old_alpha.shape,bool)
    for region in plan['regions']:
        mask = folder/(region['id']+'_core.png')
        with Image.open(mask) as im:
            protected |= np.asarray(im)>0
    samples = []
    fixes = plan['pocket_fixes'][-1:] if new_fix_only else plan['pocket_fixes']
    for fix in fixes:
        origin = inside_run(run,Path(fix['revision']))
        index_path = inside_run(run,origin/'pocket_index.json')
        index = flow.read(index_path)
        ids_path = inside_run(run,origin/'pocket_ids.png')
        if (digest(index_path)!=fix['index_sha256'] or digest(ids_path)!=index['ids_sha256'] or
                digest(origin/'subject.png')!=index['candidate_sha256'] or
                index['source_sha256']!=plan['source_sha256'] or index['background']!=plan['background']):
            raise ValueError('Pocket provenance changed; inspect the source and generate a fresh plan.')
        with Image.open(ids_path) as im:
            ids = np.array(im)
        for number in fix['ids']:
            entry = next(e for e in index['entries'] if e['id']==number)
            x0,y0,x1,y1 = entry['box']
            left,top = max(0,x0-6),max(0,y0-6)
            s = np.s_[top:min(ids.shape[0],y1+6),left:min(ids.shape[1],x1+6)]
            local = rgba[s]
            before = local.copy()
            changed = apply_component(local,rgb[s],old_alpha[s],ids[s]==number,bg,(ids[s]!=number)&(ids[s]!=0))
            if np.any(protected[s]&changed):
                raise ValueError(f'Pocket #{number} overlaps a protected core. Revise the region scope instead.')
            if not changed.any():
                raise ValueError(f'Pocket #{number} no longer changes this candidate; reassess the revision.')
            # At source scale, compare an actual changed boundary rather than a resized page overview.
            yy,xx = np.where(changed & ~nd.binary_erosion(changed))
            pick = np.argmin(np.abs(local[yy,xx,3].astype(int)-128))
            x,y = int(xx[pick]),int(yy[pick])
            detail = np.s_[max(0,y-44):y+45,max(0,x-55):x+56]
            samples.append((f"{fix['revision']} #{number} ({left+x},{top+y})",
                            Image.fromarray(rgb[s][detail]),Image.fromarray(before[detail]),Image.fromarray(local[detail])))
    if not rgba[...,3].any():
        raise ValueError('Patched output is fully transparent.')
    board = Image.new('RGB',(600,24+114*len(samples)),'#d7dbe0')
    draw = ImageDraw.Draw(board)
    draw.text((3,3),'Source            Before/light      After/light       Before/color      After/color',fill='black')
    for row,(label,src,old,new) in enumerate(samples):
        top = 24+row*114
        draw.text((3,top),label,fill='black')
        for i,tile in enumerate((src,extract.composite(old,(245,245,245)),extract.composite(new,(245,245,245)),
                                 extract.composite(old,(45,105,115)),extract.composite(new,(45,105,115)))):
            board.paste(tile,(i*120,top+17))
    board.save(folder/'pocket_edges.png',compress_level=1)
    Image.fromarray(rgba).save(folder/'subject.png',compress_level=1)
    Image.fromarray(rgba[...,3]).save(folder/'alpha.png',compress_level=1)
    extract.inspection_images(rgb,rgba,folder,plan.get('detail_crop'))
    report.update(candidate_sha256=digest(folder/'subject.png'),pocket_fixes=plan['pocket_fixes'])
    flow.write(folder/'pipeline_report.json',report)


def patch(run,revision,ids,notes,board_viewed,viewed):
    source,run,folder,report = current(run,revision)
    plan = flow.read(folder/'plan.json')
    if not board_viewed or not notes.strip():
        raise ValueError('Inspect the numbered board and explain the selected holes.')
    if report['errors'] or plan['iteration']>=2:
        raise ValueError('Resolve numerical errors; at most two revisions are allowed.')
    index_path = inside_run(run,folder/'pocket_index.json')
    index = flow.read(index_path)
    if (index['revision']!=revision or index['source_sha256']!=report['source_sha256'] or
            index['candidate_sha256']!=report['candidate_sha256'] or
            digest(inside_run(run,folder/'pocket_board.png'))!=index['board_sha256'] or
            digest(inside_run(run,folder/'pocket_ids.png'))!=index['ids_sha256']):
        raise ValueError('Pocket index or evidence is stale; open the regenerated board.')
    available = {e['id'] for e in index['entries']}
    if not ids or set(ids)-available or len(set(ids))!=len(ids):
        raise ValueError('Supply distinct IDs shown on this revision of the board.')
    flow.review(run,'revise',notes,viewed,['composite'])
    plan.setdefault('pocket_fixes',[]).append({'revision':revision,'index_sha256':digest(index_path),
                                                'ids':ids,'reason':notes})
    state = flow.read(run/flow.STATE)
    plan['iteration']+=1
    plan['previous_report']=str(folder/'pipeline_report.json')
    # Unchanged layer evidence is immutable. Never write into a linked candidate or inherit approval.
    name = f"v{plan['iteration']+1}"
    label = name
    attempt = 1
    while (run/name).exists():
        attempt += 1
        name = f'{label}-a{attempt}'
    dest = inside_run(run,Path(name))
    dest.mkdir()
    started = time.perf_counter()
    flow.write(dest/'plan.json',plan)
    report.update(iteration=plan['iteration'],candidate=str(dest/'subject.png'))
    flow.write(dest/'pipeline_report.json',report)
    shutil.copyfile(folder/'subject.png',dest/'subject.png')
    for item in folder.iterdir():
        if (item.name in ('region_overlay.jpg','background_exterior.png','background_enclosed_candidates.png') or
                any(item.name.endswith('_'+suffix+'.png') for suffix in ('mask','core','trimap','background_adjacency','candidate'))):
            immutable_evidence_link(inside_run(run,item),dest/item.name)
    replay(source,run,name,plan,new_fix_only=True)
    rendered = time.perf_counter()
    flow.evidence(run,name)
    flow.write(dest/'timing.json',{'plan_seconds':0,'render_seconds':round(rendered-started,3),
                                   'evidence_seconds':round(time.perf_counter()-rendered,3)})
    state.update(revision=name,elapsed_seconds=round(rendered-started,3))
    staged = dest/'next-workflow.json'
    flow.write(staged,state)
    os.replace(staged,run/flow.STATE)
    return flow.summary(run,name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(dest='action',required=True)
    for action in ('list','patch'):
        cmd = actions.add_parser(action)
        cmd.add_argument('--run',required=True,type=Path)
        cmd.add_argument('--revision',required=True)
        if action=='patch':
            cmd.add_argument('--ids',type=int,nargs='+',required=True)
            cmd.add_argument('--notes',required=True)
            cmd.add_argument('--board-viewed',action='store_true')
            cmd.add_argument('--viewed',nargs='+',required=True,choices=[*flow.REVIEW_VIEWS,'pocket_edges'])
    args=parser.parse_args()
    if args.action=='list':
        result=list_pockets(args.run,args.revision)
    else:
        result=patch(args.run,args.revision,args.ids,args.notes,args.board_viewed,args.viewed)
    print(json.dumps(result,ensure_ascii=True,separators=(',',':')))


if __name__=='__main__':
    try:
        main()
    except (ValueError,OSError,KeyError) as exc:
        sys.exit(str(exc))
