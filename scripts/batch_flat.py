"""Numbered source and candidate contact sheets for visually selected flat artwork."""
from __future__ import annotations

import argparse
from concurrent.futures import ProcessPoolExecutor
import json
import math
import os
from pathlib import Path
import time

from PIL import Image, ImageDraw, ImageOps
import numpy as np
import workflow as flow

SOURCE = 'batch-sources.json'
REVIEW = 'batch-candidates.json'


def page(folder, title, jobs, draw_tile, cell, columns, per_page):
    paths = []
    for offset in range(0, len(jobs), per_page):
        group = jobs[offset:offset+per_page]
        w,h = cell
        board = Image.new('RGB',(min(len(group),columns)*w, math.ceil(len(group)/columns)*h), '#e2e5e8')
        for index,job in enumerate(group):
            tile = Image.new('RGB',cell,'#e2e5e8')
            ImageDraw.Draw(tile).text((10,4),'#'+str(job['id']), fill='black',stroke_width=0)
            draw_tile(tile,job)
            board.paste(tile,((index%columns)*w,(index//columns)*h))
        target = flow.inside_run(folder,Path(f'{title}-{offset//per_page+1}.jpg'))
        board.save(target,quality=94,subsampling=0)
        paths.append(str(target))
    return paths


def source_tile(tile, job):
    with Image.open(job['source']) as im:
        preview = ImageOps.exif_transpose(im)
        preview.thumbnail((tile.width-12,tile.height-26))
        # Preserve existing transparency in the preview on a neutral background.
        bg = Image.new('RGBA',preview.size,'#878787')
        bg.alpha_composite(preview.convert('RGBA'))
        tile.paste(bg.convert('RGB'),((tile.width-preview.width)//2,23))


def source_sheets(sources, candidate_only=False):
    result = flow.batch(sources, candidate_only)
    jobs = result['jobs']
    if not jobs:
        return result
    for i,job in enumerate(jobs,1):
        job['id'] = i
    owner = Path(jobs[0]['run'])
    readable, failed = [], list(result['errors'])
    for job in jobs:
        try:
            with Image.open(job['source']) as im:
                im.verify()
            readable.append(job)
        except (OSError,ValueError) as exc:
            failed.append(dict(job,error=str(exc)))
    # Include failed owned runs in the response so they can be discarded explicitly.
    pages = page(owner,'source-sheet',readable,source_tile,(380,420),4,8)
    manifest = {'jobs':readable,'pages':pages}
    for job in jobs:
        flow.write(Path(job['run'])/SOURCE,manifest)
    return {'run':str(owner),'jobs':jobs,'source_pages':pages,'errors':failed,
            'next':'View the numbered sources. Dispatch ambiguous/complex IDs individually now; batch-flat only for visually confirmed flat IDs.'}


def selected_records(entries, jobs):
    index = {j['id']:j for j in jobs}
    selection = {}
    for item in entries:
        number = int(item[0])
        if number not in index or number in selection or not item[-1].strip():
            raise ValueError('Unknown/duplicate image ID or empty observation.')
        selection[number] = (index[number], *item[1:])
    return selection


def render_one(task):
    job,reason = task
    try:
        source,run,_ = flow.owned(job['run'])
        if str(source) != job['source'] or (run/flow.STATE).exists():
            raise ValueError('Source mismatch or an existing candidate: inspect its individual status.')
        started = time.perf_counter()
        recipe = {'profile':'flat','reason':reason}
        # Group members have already been viewed. compile_plan performs the
        # full source analysis; coordinate proposals serve individual complex work.
        plan = flow.compile_plan(source,run,recipe)
        response = flow.render_plan(source,run,plan,'v1',recipe,time.perf_counter()-started,flat_board=True)
        folder = run/response['revision']
        return dict(job,revision=response['revision'],status=response['status'],
                    candidate_sha256=flow.read(folder/'pipeline_report.json')['candidate_sha256'],
                    errors=response['errors'],warnings=response['warnings'])
    except (ValueError,OSError,KeyError,RuntimeError) as exc:
        return dict(job,status='requires_individual_attention',error=str(exc))


def flat_evidence(folder, rgb, rgba):
    """Build review tiles in the renderer while RGB/RGBA are resident."""
    source = Image.fromarray(rgb)
    candidate = Image.fromarray(rgba)
    tile = Image.new('RGB',(720,690),'#e2e5e8')
    draw = ImageDraw.Draw(tile)

    def panel(im, column, row, label):
        x,y = column*240,row*235
        im.thumbnail((230,208))
        tile.paste(im, (x+(240-im.width)//2,y+22+(208-im.height)//2))
        draw.text((x+5,y+3),label,fill='black')

    orig = source.copy()
    orig.thumbnail((230,208))
    orig.save(folder/'region_overlay.jpg',quality=94)
    panel(orig,0,0,'Source')
    panel(candidate.getchannel('A').convert('RGB'),1,0,'Alpha')
    panel(orig,2,0,'Flat scope: full canvas')
    # This preview uses premultiplied-alpha resizing; native samples below
    # are composited at the candidate's original pixel resolution.
    small = candidate.copy()
    small.thumbnail((230,208))
    for i,(label,bg) in enumerate((('Light',(245,245,245)),('Dark',(28,28,32)),('Color',(45,105,115)))):
        panel(flow.engine.composite(small,bg),i,1,label)
    alpha = rgba[...,3]
    h,w = alpha.shape
    boundary = (alpha>0)&(alpha<255)
    if not boundary.any():
        boundary[:,1:] = alpha[:,1:]!=alpha[:,:-1]
        boundary[1:,:] |= alpha[1:,:]!=alpha[:-1,:]
    # Row-wise counts keep memory bounded on dense halftones.
    counts = np.cumsum(boundary.sum(axis=1))
    if counts[-1]:
        n = int(counts[-1])//3
        y = int(np.searchsorted(counts,n,side='right'))
        x = int(np.flatnonzero(boundary[y])[n-(int(counts[y-1]) if y else 0)])
    else:
        x,y = w//2,h//2
    cw,ch = min(w,224),min(h,176)
    x,y = max(0,min(x-cw//2,w-cw)),max(0,min(y-ch//2,h-ch))
    box = (x,y,x+cw,y+ch)
    local = candidate.crop(box)
    detail = Image.new('RGB',(3*cw,ch))
    for i,(label,im) in enumerate((('Original',source.crop(box)),('Light',flow.engine.composite(local,(245,245,245))),
                                    ('Color',flow.engine.composite(local,(45,105,115))))):
        detail.paste(im,(i*cw,0))
        panel(im,i,2,f'{label} edge @ {x},{y}')
    detail.save(folder/'edge_detail.png',compress_level=1)
    board = folder/'flat-sheet-tile.png'
    tile.save(board,compress_level=1)
    flow.write(folder/'evidence.json',{'structure':str(board),'overview':str(board),
              'edge_detail':str(folder/'edge_detail.png'),'full_alpha':str(folder/'alpha.png'),'region_details':[]})


def expand_flat(run):
    source,run,_ = flow.owned(run)
    rev = flow.read(run/flow.STATE)['revision']
    folder = flow.inside_run(run,Path(rev))
    if (folder/'flat-sheet-tile.png').is_file() and not (folder/'preview.png').is_file():
        rgb,_,_ = flow.engine.read_image(source)
        with Image.open(folder/'subject.png') as im:
            flow.engine.inspection_images(rgb,np.array(im),folder,None)
        ImageOps.contain(Image.fromarray(rgb),(1000,1200)).save(folder/'region_overlay.jpg',quality=94)
        flow.evidence(run,rev)
    return flow.summary(run,rev)


def review_tile(tile, job):
    folder = Path(job['run'])/job['revision']
    with Image.open(folder/'flat-sheet-tile.png') as board:
        tile.paste(board,(0,24))


def render_selection(anchor, picks, source_viewed, workers):
    if not source_viewed:
        raise ValueError('Actually view the numbered source pages first.')
    if not 1 <= workers <= 8:
        raise ValueError('Flat workers must be between 1 and 8.')
    _,anchor,_ = flow.owned(anchor)
    jobs = flow.read(flow.inside_run(anchor,Path(SOURCE)))['jobs']
    selected = selected_records(picks,jobs)
    if not selected:
        raise ValueError('Select at least one confirmed flat image; otherwise dispatch individually.')
    tasks = list(selected.values())
    # Separate processes: the common renderer sets run-local environment and redirects stdout.
    max_pixels = 1
    for job,_ in tasks:
        with Image.open(job['source']) as im:
            w,h = im.size
            max_pixels = max(max_pixels,w*h)
            job['size'] = list(im.size if im.getexif().get(274,1)<5 else (h,w))
    # Budget simultaneous full-resolution arrays; a large single image always gets a slot.
    count = min(len(tasks),workers,os.cpu_count() or 1,max(1,16000000//max_pixels))
    if count == 1:
        rendered = list(map(render_one,tasks))
    else:
        with ProcessPoolExecutor(count) as pool:
            rendered = list(pool.map(render_one,tasks))
    ready = [j for j in rendered if j['status']=='needs_visual_review']
    result = {'workers':count,'deferred':[j for j in jobs if j['id'] not in selected],
              'exceptions':[j for j in rendered if j not in ready]}
    if ready:
        owner = Path(ready[0]['run'])
        pages = page(owner,'candidate-sheet',ready,review_tile,(720,718),2,4)
        manifest = {'jobs':ready,'pages':[{'path':p,'sha256':flow.digest(Path(p))} for p in pages]}
        flow.write(owner/REVIEW,manifest)
        result.update(review_run=str(owner),review_pages=pages,
                      candidates=[{'id':j['id'],'run':j['run'],'revision':j['revision'],'warnings':j['warnings']} for j in ready])
    return result


def decide_group(anchor, items, viewed):
    _,anchor,_ = flow.owned(anchor)
    manifest = flow.read(flow.inside_run(anchor,Path(REVIEW)))
    jobs = manifest['jobs']
    selection = selected_records(items,jobs)
    if set(selection) != {j['id'] for j in jobs}:
        raise ValueError('Decide each displayed ID; defer any image needing individual review.')
    if not set(flow.REVIEW_VIEWS).issubset(viewed):
        raise ValueError('Actually inspect all required views before submitting batch decisions.')
    for entry in manifest['pages']:
        if flow.digest(flow.inside_run(anchor,Path(entry['path']))) != entry['sha256']:
            raise ValueError('Candidate sheet has changed. Review individual candidates.')
    # Validate all inputs before recording even the first decision.
    for job,decision,notes in selection.values():
        if decision not in ('pass','defer','blocked','revise'):
            raise ValueError('Decision must be pass, defer, blocked, or revise.')
        _,run,_ = flow.owned(job['run'])
        revision = flow.read(run/flow.STATE)['revision']
        if revision != job['revision'] or flow.digest(flow.inside_run(run,Path(revision)/'subject.png')) != job['candidate_sha256']:
            raise ValueError('Stale numbered candidate; review the new individual revision.')
    results = []
    for job,decision,notes in selection.values():
        # "revise" in this route refers to the sole flat base. Other scopes
        # (including background and local pockets) use the individual review.
        if decision != 'defer':
            flow.decide(job['run'],job['revision'],decision,notes,viewed,
                        ['base'] if decision=='revise' else [],worker=True)
        result = {'id':job['id'],'run':job['run'],'decision':decision}
        if decision == 'defer':
            result['individual'] = expand_flat(job['run'])
        results.append(result)
    # Keep the contact sheet available until all associated decisions are recorded.
    for item in sorted(results,key=lambda i:Path(i['run'])==anchor):
        if item['decision']=='pass':
            try:
                item.update(flow.finish(item['run']))
            except (ValueError,OSError,KeyError) as exc:
                item['error'] = str(exc)
    return {'results':results}


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='action',required=True)
    p = sub.add_parser('batch-sheet')
    p.add_argument('inputs',nargs='+',type=Path)
    p.add_argument('--candidate-only',action='store_true')
    p = sub.add_parser('batch-flat')
    p.add_argument('--run',type=Path,required=True)
    p.add_argument('--pick',nargs=2,action='append',required=True,metavar=('ID','REASON'))
    p.add_argument('--source-viewed',action='store_true')
    p.add_argument('--workers',type=int,default=4)
    p = sub.add_parser('expand-flat')
    p.add_argument('--run',type=Path,required=True)
    p = sub.add_parser('batch-decide')
    p.add_argument('--run',type=Path,required=True)
    p.add_argument('--item',nargs=3,action='append',required=True,metavar=('ID','DECISION','NOTE'))
    p.add_argument('--viewed',nargs='+',choices=flow.REVIEW_VIEWS,required=True)
    args = parser.parse_args(argv)
    if args.action=='batch-sheet':
        result = source_sheets(args.inputs,args.candidate_only)
    elif args.action=='batch-flat':
        result = render_selection(args.run,args.pick,args.source_viewed,args.workers)
    elif args.action=='expand-flat':
        result = expand_flat(args.run)
    else:
        result = decide_group(args.run,args.item,args.viewed)
    print(json.dumps(result,ensure_ascii=True,separators=(',',':')))
    return 0
