"""Compact production facade. Semantic choices and visual approval stay with the agent.

No downloads, implicit approvals, automatic publishing, or changes to pixel solvers.
All plans, provenance, revision state and diagnostics live in the owned image run.
"""
from __future__ import annotations

import argparse
from contextlib import redirect_stdout, redirect_stderr
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from bootstrap import activate_paths, entrypoint


def action_profile(argv):
    """Choose before binary imports; a basic host must not strand layered work."""
    try:
        if 'details' in argv and '--crop' not in argv:
            return 'layered'
        if 'process' in argv and '--recipe' in argv:
            path = Path(argv[argv.index('--recipe')+1])
            if not path.is_absolute():
                path = Path(argv[argv.index('--run')+1])/path
            value = json.loads(path.read_text(encoding='utf-8'))
            return 'layered' if value.get('profile') != 'flat' or value.get('regions') else 'basic'
        if 'revise' in argv:
            run = Path(argv[argv.index('--run')+1])
            state = json.loads((run/'workflow.json').read_text(encoding='utf-8'))
            plan = json.loads((run/state['revision']/'plan.json').read_text(encoding='utf-8'))
            return 'layered' if plan.get('regions') or plan.get('pocket_fixes') else 'basic'
    except (OSError, ValueError, IndexError, KeyError):
        pass  # Argument/file errors are reported by the regular validated CLI.
    return 'basic'


if __name__ == '__main__':
    required_profile = action_profile(sys.argv[1:])
    entrypoint(required_profile)
    if required_profile == 'layered' and os.environ.get('SBE_RUNTIME_PROFILE') != 'layered':
        from bootstrap import probe
        selected_check = probe(json.loads(os.environ.get('SBE_RUNTIME_PATHS', '[]')), sys.executable, 'layered')
        # A coordinator may have inherited a valid basic-only environment.
        # Re-resolve offline, rather than installing or attempting mixed ABI imports.
        if selected_check.returncode:
            os.environ.pop('SBE_RUNTIME_CHILD', None)
            entrypoint('layered')
        else:
            os.environ['SBE_RUNTIME_PROFILE'] = 'layered'
else:
    activate_paths()

import numpy as np
from PIL import Image, ImageDraw, ImageOps
import extract as engine
from workspace import (MARKER, digest, inside_run, prepare, publish, cleanup,
                       source_paths, final_available, validate_run)

PROFILES = ('flat', 'subject', 'mixed', 'glow', 'ct', 'fur')
STATE = 'workflow.json'
REVIEW_VIEWS = ['light', 'dark', 'color', 'alpha', 'region_overlay', 'edge_detail']


def write(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n', encoding='utf-8')


def read(path):
    return json.loads(Path(path).read_text(encoding='utf-8'))


def owned(run, require_unchanged=True):
    run = Path(run).absolute()
    record = read(run / MARKER)
    source, run, _, record = validate_run(Path(record['source']), run)
    if require_unchanged and digest(source) != record['source_sha256']:
        raise ValueError('Source changed; start a new run instead of reusing stale analysis.')
    for key, value in {'TMP': str(run/'runtime-temp'), 'TEMP': str(run/'runtime-temp'),
                       'TMPDIR': str(run/'runtime-temp'), 'PYTHONDONTWRITEBYTECODE': '1'}.items():
        os.environ[key] = value
    return source, run, record


def batch(sources, candidate_only=False):
    """Check the whole batch before preparing anything; no serial image pilot."""
    planned, seen, finals = [], set(), {}
    for raw in sources:
        source, _, final = source_paths(Path(raw))
        key, final_key = os.path.normcase(str(source)), os.path.normcase(str(final))
        if key in seen:
            continue
        seen.add(key)
        if final_key in finals:
            raise ValueError(f'Final name collision: {source} and {finals[final_key]} -> {final}')
        finals[final_key] = source
        if not candidate_only:
            final_available(final)
        planned.append(source)
    jobs = []
    errors = []
    for source in planned:
        try:
            info = prepare(source, candidate_only)
            jobs.append({k: info[k] for k in ('source', 'run', 'working_directory', 'final')})
        except OSError as exc:
            errors.append({'source': str(source), 'error': str(exc)})
    return {'jobs': jobs, 'dispatch': 'parallel_now', 'worker_limit': 8,
            'errors': errors,
            'next': 'Each worker calls inspect with its assigned run; no first-image pilot.'}


def propose_boxes(original, background):
    """Coarse contrast groups for prompting only. No full-resolution segmentation."""
    from PIL import ImageFilter
    small = ImageOps.contain(original, (144, 144))
    distance = np.max(np.abs(np.asarray(small, dtype=np.int16) - background), axis=2)
    mask = Image.fromarray((distance > 32).astype(np.uint8)*255).filter(ImageFilter.MaxFilter(3))
    pixels = mask.load()
    w, h = mask.size
    groups = []
    for y in range(h):
        for x in range(w):
            if not pixels[x, y]:
                continue
            stack = [(x,y)]
            pixels[x,y] = 0
            x0 = x1 = x
            y0 = y1 = y
            area = 0
            while stack:
                u,v = stack.pop()
                area += 1
                x0,x1,y0,y1 = min(x0,u),max(x1,u),min(y0,v),max(y1,v)
                for a,b in ((u-1,v),(u+1,v),(u,v-1),(u,v+1)):
                    if 0 <= a < w and 0 <= b < h and pixels[a,b]:
                        pixels[a,b] = 0
                        stack.append((a,b))
            if area >= max(12, w*h*.003):
                groups.append((area,[x0*original.width//w,y0*original.height//h,
                                      ((x1+1)*original.width+w-1)//w,((y1+1)*original.height+h-1)//h]))
    return {str(i):box for i,(_,box) in enumerate(sorted(groups,reverse=True)[:16],1)}


def inspect(run):
    started = time.perf_counter()
    source, run, record = owned(run)
    folder = run/'analysis'
    if (folder/'brief.json').exists():
        try:
            cached = read(folder/'brief.json')
            if (cached.get('source') == str(source) and 'suggested_boxes' in cached and
                    Path(cached['source_view']).is_file() and Path(cached['coordinate_view']).is_file()):
                return cached
        except (ValueError, OSError, KeyError):
            pass
    folder.mkdir(exist_ok=True)
    rgb, alpha, notes = engine.read_image(source)
    config = dict(engine.DEFAULTS)
    _, _, _, analysis = engine.analyze(rgb, alpha, config)
    write(folder/'analysis.json', analysis)
    original = Image.fromarray(rgb)
    grid = ImageOps.contain(original, (1200, 1200))
    boxes = propose_boxes(original, np.asarray(analysis['background_rgb']))
    draw = ImageDraw.Draw(grid)
    factor = grid.width/original.width
    spacing = max(50, round(max(original.size)/10/50)*50)
    for x in range(0, original.width, spacing):
        at = round(x*factor)
        draw.line((at, 0, at, grid.height), fill='#f06060')
        draw.text((at+3, 3), str(x), fill='white', stroke_width=1, stroke_fill='black')
    for y in range(spacing, original.height, spacing):
        at = round(y*factor)
        draw.line((0, at, grid.width, at), fill='#f06060')
        draw.text((3, at+3), str(y), fill='white', stroke_width=1, stroke_fill='black')
    for number,(x0,y0,x1,y1) in boxes.items():
        draw.rectangle((x0*factor,y0*factor,x1*factor,y1*factor),outline='cyan',width=2)
        draw.text((x0*factor+2,y0*factor+2), '#'+number, fill='cyan',stroke_width=2,stroke_fill='black')
    grid.save(folder/'coordinate_grid.jpg', quality=94)
    brief = {'run': str(run), 'source': str(source), 'size': list(original.size),
             'source_view': str(source), 'coordinate_view': str(folder/'coordinate_grid.jpg'),
             'suggested_boxes': boxes, 'suggested_method': analysis['proposed_method'],
             'inspect_seconds': round(time.perf_counter()-started,3),
             'proposed_background': analysis['background_rgb'],
             'background_confidence': analysis['border']['confidence'],
             'proposed_inks': analysis['inks'], 'fit_p95': analysis['fit_residual_p95'],
             'existing_transparency': analysis['existing_transparency_fraction'],
             'warnings': analysis['warnings'] + notes,
             'next': 'Actually view source; choose profile and semantic regions, then process.'}
    write(folder/'brief.json', brief)
    return brief


def selector(region, kind):
    if 'selector' in region:
        result = deepcopy(region['selector'])
    elif 'box' in region or region.get('positive'):
        if kind in ('opaque_subject', 'fur', 'panel'):
            target = {k: region[k] for k in ('box', 'positive', 'negative') if k in region}
            result = {'backend': 'mobilesam', 'targets': [target]}
        else:
            if 'box' not in region:
                raise ValueError('Ink/remove scope needs a box or explicit selector.')
            result = {'backend': 'box', 'box': region['box']}
    elif region.get('targets'):
        result = {'backend': 'mobilesam', 'targets': deepcopy(region['targets'])}
    else:
        raise ValueError(f'{region.get("id", kind)} needs an explicit scope.')
    if result.get('backend') == 'mobilesam':
        result.setdefault('expected_instances', len(result.get('targets', [])))
    if kind in ('ink', 'remove') and result.get('backend', 'all') == 'all':
        raise ValueError('Regional ink/remove cannot default to the whole image; give a scope.')
    return result


def compile_plan(source, run, recipe):
    allowed = {'profile', 'reason', 'intent', 'background', 'base', 'regions', 'detail_crop'}
    if set(recipe)-allowed:
        raise ValueError(f'Unknown recipe fields: {sorted(set(recipe)-allowed)}')
    profile = recipe.get('profile')
    if profile not in PROFILES or not recipe.get('reason'):
        raise ValueError('View the source, then provide profile and a concrete semantic reason.')
    rgb, alpha, _ = engine.read_image(source)
    background = deepcopy(recipe.get('background', {}))
    cfg = dict(engine.DEFAULTS)
    if 'rgb' in background:
        cfg['background_rgb'] = background['rgb']
    if background.get('known_points'):
        cfg['background_points'] = background['known_points']
    if recipe.get('base', {}).get('inks'):
        cfg['inks'] = recipe['base']['inks']
    bg, inks, _, stats = engine.analyze(rgb, alpha, cfg)
    if not stats['explicit_background'] and (stats['border']['confidence'] < .65 or
                                             stats['existing_transparency_fraction'] > .01):
        raise ValueError('Background is ambiguous; supply measured RGB/known background points.')
    background.setdefault('rgb', bg.tolist())
    background.setdefault('known_points', [])
    background.setdefault('tolerance', 16)
    # These are the existing renderer defaults, assembled without inventing pixels.
    default_base = 'inks' if profile == 'flat' else ('connected' if profile in ('subject', 'mixed') else 'transparent')
    base = {'method': default_base}
    base.update(deepcopy(recipe.get('base', {})))
    if base['method'] == 'inks':
        base.setdefault('inks', inks)
        if not base['inks']:
            raise ValueError('No ink palette; sample a solid interior or choose a subject recipe.')
    if profile == 'fur' and base['method'] != 'transparent':
        raise ValueError('Fur requires transparent base; add lettering as scoped ink regions.')
    regions = []
    default_kind = {'subject': 'opaque_subject', 'mixed': 'opaque_subject',
                    'glow': 'opaque_subject', 'ct': 'opaque_subject', 'fur': 'fur'}
    for index, raw in enumerate(recipe.get('regions', [])):
        if 'box_id' in raw:
            if any(k in raw for k in ('selector','box','targets')):
                raise ValueError('Use either box_id or an explicit scope.')
            raw = dict(raw)
            raw['box'] = read(run/'analysis'/'brief.json')['suggested_boxes'][str(raw.pop('box_id'))]
        kind = raw.get('kind', default_kind.get(profile))
        if kind is None:
            raise ValueError('A flat regional operation must specify its kind.')
        allowed_region = {'id', 'kind', 'priority', 'selector', 'box', 'positive', 'negative',
                          'targets', 'edge', 'matting', 'inks', 'settings', 'around', 'radius',
                          'inner_width', 'min_chroma', 'noise_floor', 'reason'}
        if set(raw)-allowed_region:
            raise ValueError(f'Unknown region fields: {sorted(set(raw)-allowed_region)}')
        region = {k: deepcopy(v) for k, v in raw.items() if k not in ('box', 'positive', 'negative', 'targets')}
        region.setdefault('id', f'region_{index+1}')
        region['kind'] = kind
        region.setdefault('priority', 10 if kind == 'ink' else 30 if kind == 'glow' else 20)
        if not (kind == 'glow' and raw.get('around')):
            region['selector'] = selector(raw, kind)
        if profile == 'ct' and kind == 'opaque_subject':
            region['selector'].setdefault('fill_holes', True)
            region['selector'].setdefault('refine_outline', 'contrast_component')
            region['selector'].setdefault('contrast_threshold', 30)
        if kind == 'ink' and not region.get('inks'):
            # Scope the proposed palette to this region, never infer it from an unrelated photo.
            sel = region['selector']
            box = sel.get('box')
            if sel.get('backend') != 'box' or not box:
                raise ValueError('Non-box ink regions require explicit inks.')
            x0, y0, x1, y1 = map(int, box)
            if not 0 <= x0 < x1 <= rgb.shape[1] or not 0 <= y0 < y1 <= rgb.shape[0]:
                raise ValueError('Ink box outside source.')
            local_cfg = dict(engine.DEFAULTS, background_rgb=background['rgb'])
            _, local_inks, _, _ = engine.analyze(rgb[y0:y1, x0:x1], alpha[y0:y1, x0:x1], local_cfg)
            region['inks'] = local_inks
        if kind == 'glow':
            # Scale the search support with the source instead of truncating a
            # large-image corona at the renderer's small 35-pixel default.
            # This only proposes support; RGB/chroma/noise gates still apply.
            region.setdefault('radius', min(128, max(35, round(min(rgb.shape[:2])*.1))))
        regions.append(region)
    kinds = {r['kind'] for r in regions}
    if profile in ('subject', 'mixed', 'ct', 'glow', 'fur') and not regions:
        raise ValueError('This profile needs subject region boxes/points; use flat for simple lettering.')
    if profile == 'glow' and not {'opaque_subject', 'glow'} <= kinds:
        raise ValueError('Glow profile needs a solid surface plus a separate fading glow region.')
    if profile == 'fur' and 'fur' not in kinds:
        raise ValueError('Fur profile needs a fur region.')
    intent = recipe.get('intent', 'exterior_background')
    if intent not in ('exterior_background', 'all_background_color', 'clean_cutout'):
        raise ValueError('Intent must be exterior_background, all_background_color or clean_cutout.')
    plan = {'schema_version': 1, 'source_sha256': digest(source),
            'oriented_size': [rgb.shape[1], rgb.shape[0]],
            'vl_review': {'inspected': True, 'branch': 'A' if len(kinds)>1 else 'B',
                          'background_kind': 'solid', 'removal_intent': intent,
                          'reason': recipe['reason']},
            'background': background, 'base': base, 'regions': regions, 'iteration': 0}
    if recipe.get('detail_crop'):
        plan['detail_crop'] = recipe['detail_crop']
    return plan


def merge(target, patch):
    result = deepcopy(target)
    for key, value in patch.items():
        result[key] = merge(result[key], value) if isinstance(value, dict) and isinstance(result.get(key), dict) else deepcopy(value)
    return result


def expand_details(run, revision, region_id=None):
    """Keep existing full-size evidence; index it without squeezing away fine detail."""
    folder = inside_run(run, Path(revision))
    report = read(folder/'pipeline_report.json')
    plan = read(folder/'plan.json')
    details = []
    if region_id and region_id not in {r['id'] for r in plan['regions'] if r['kind'] not in ('ink','remove')}:
        raise ValueError('Unknown protected region; use a named protected region or --crop X Y W H.')
    rgb, _, _ = engine.read_image(Path(report['source']))
    rgba = np.array(Image.open(folder/'subject.png'))
    # One automatic crop near the top can miss the entire protected subject.
    # Cover each non-ink object's boundary with source-pixel crops, not a thumbnail.
    for region in plan['regions']:
        if region_id and region['id'] != region_id:
            continue
        if region['kind'] in ('ink', 'remove'):
            continue
        mask_path = folder/(region['id']+'_mask.png')
        if not mask_path.exists():
            continue
        mask = np.array(Image.open(mask_path)) > 0
        from scipy.ndimage import binary_erosion
        ys, xs = np.where(mask & ~binary_erosion(mask))
        if not len(xs):
            continue
        indexes = [np.argmin(ys), np.argmax(xs), np.argmax(ys), np.argmin(xs)]
        for direction, ix in zip(('top', 'right', 'bottom', 'left'), indexes):
            w, h = rgb.shape[1], rgb.shape[0]
            cw, ch = min(w, 300), min(h, 220)
            x, y = min(max(0, int(xs[ix])-cw//2), w-cw), min(max(0, int(ys[ix])-ch//2), h-ch)
            detail_dir = folder/'details'/(region['id']+'-'+direction)
            detail_dir.mkdir(parents=True, exist_ok=True)
            if (detail_dir/'edge_detail.png').is_file():
                details.append(str(detail_dir/'edge_detail.png'))
                continue
            # Enlarge original pixels; no redundant four-background overview per crop.
            local_rgb, local_rgba = rgb[y:y+ch, x:x+cw], rgba[y:y+ch, x:x+cw]
            key = hashlib.sha256((region['id']+direction+str((x,y,cw,ch))).encode()+local_rgb.tobytes()+local_rgba.tobytes()).hexdigest()
            cache = run/'review_cache'; cache.mkdir(exist_ok=True)
            cached = cache/(key[:24]+'.png')
            provenance = cached.with_suffix('.json')
            if cached.is_file() and provenance.is_file() and read(provenance).get('key') == key:
                from layers import immutable_evidence_link
                immutable_evidence_link(cached, detail_dir/'edge_detail.png')
                details.append(str(detail_dir/'edge_detail.png'))
                continue
            size = (cw*3, ch*3)
            canvas = Image.new('RGB', (size[0]*3, size[1]+28), '#d7dbe0')
            labels = ImageDraw.Draw(canvas)
            local = Image.fromarray(local_rgba)
            pieces = [Image.fromarray(local_rgb), engine.composite(local, (235,235,235)),
                      engine.composite(local, (45,105,115))]
            for i, (piece, label) in enumerate(zip(pieces, ('Original', 'Light', 'Color'))):
                labels.text((i*size[0]+5, 7), region['id']+' '+direction+' '+label, fill='black')
                canvas.paste(piece.resize(size, Image.Resampling.NEAREST), (i*size[0], 28))
            canvas.save(cached, compress_level=3)
            write(provenance, {'key': key})
            from layers import immutable_evidence_link
            immutable_evidence_link(cached, detail_dir/'edge_detail.png')
            details.append(str(detail_dir/'edge_detail.png'))
    return details


def evidence(run, revision):
    folder = inside_run(run, Path(revision))
    report = read(folder/'pipeline_report.json')
    board = Image.new('RGB', (1440, 1180), '#d7dbe0')
    draw = ImageDraw.Draw(board)

    def tile(im, box, title):
        x,y,w,h = box
        draw.text((x+5,y+3), title, fill='black')
        im.thumbnail((w,h-22))
        board.paste(im,(x+(w-im.width)//2,y+22))

    with Image.open(report['source']) as src:
        tile(ImageOps.exif_transpose(src).convert('RGB'),(0,0,360,460),'Source')
    for i,(file,label) in enumerate((('alpha.png','Alpha'),('region_overlay.jpg','Regions')),1):
        with Image.open(folder/file) as im:
            tile(im.convert('RGB'),(0 if i==1 else 360,460,360,460),label)
    with Image.open(folder/'preview.png') as composites:
        w,h = composites.size
        tile(composites.crop((w//2,h//2,w,h)),(360,0,360,460),'Result')
        tile(composites.copy(),(720,0,720,920),'Composites: light / gray / dark / color')
    with Image.open(folder/'edge_detail.png') as detail:
        # Existing triptych has three equal panels at up to 3x source sampling.
        # Preserve at least source sampling in the board's 480 px wide panels.
        tile(detail.copy(),(0,920,1440,260),'Critical edge: original / light / color (expand if unclear)')
    board.save(folder/'review_board.jpg',quality=94)
    result = {'overview': str(folder/'preview.png'), 'structure': str(folder/'review_board.jpg'),
              'edge_detail': str(folder/'edge_detail.png'), 'region_details': [],
              'full_alpha': str(folder/'alpha.png')}
    if (folder/'pocket_edges.png').exists():
        result['pocket_edges'] = str(folder/'pocket_edges.png')
    write(folder/'evidence.json', result)
    return result


def summary(run, revision):
    folder = inside_run(run, Path(revision))
    report = read(folder/'pipeline_report.json')
    status = 'qa_failed' if report['errors'] else 'needs_visual_review'
    decision = None
    review_path = folder/'vl_review.json'
    if review_path.exists():
        approval = read(review_path)
        if approval.get('candidate_sha256') == digest(folder/'subject.png'):
            decision = approval.get('decision')
            if not report['errors']:
                status = {'pass': 'approved', 'revise': 'needs_revision', 'blocked': 'blocked'}.get(decision, status)
    next_action = {'approved': 'Coordinator: finish after all run users stop.',
                   'needs_revision': 'Revise only named failed regions.', 'blocked': 'Report limitation; coordinator may discard.'}.get(
                       status, 'View evidence; approve or identify failed region IDs. No automatic visual pass.')
    paths = read(folder/'evidence.json')
    compact = {k: ([str(Path(p).relative_to(folder)) for p in v] if isinstance(v,list)
                    else str(Path(v).relative_to(folder))) for k,v in paths.items()}
    timing_path = folder/'timing.json'
    return {'run': str(run), 'revision': revision, 'candidate': str(folder/'subject.png'),
            'timing': read(timing_path) if timing_path.is_file() else {},
            'status': status, 'decision': decision,
            'errors': report['errors'], 'warnings': report['warnings'],
            'evidence_directory': str(folder), 'evidence': compact,
            'next': next_action}


def process(run, recipe, source_viewed=False):
    source, run, _ = owned(run)
    if not source_viewed:
        raise ValueError('Actually view the source, then attest with --source-viewed.')
    if (run/STATE).exists():
        raise ValueError('This run already has a candidate; use revise after an actual review.')
    if not (run/'analysis'/'brief.json').exists():
        inspect(run)
    started = time.perf_counter()
    plan = compile_plan(source, run, recipe)
    return render_plan(source, run, plan, 'v1', recipe, time.perf_counter()-started)


def render_plan(source, run, plan, revision, recipe=None, planning_seconds=0, *, flat_board=False):
    # Failed attempts remain owned scratch; correcting a recipe must not collide
    # with an incomplete earlier directory or consume a semantic revision.
    label = revision
    attempt = 1
    while (run/revision).exists():
        attempt += 1
        revision = f'{label}-a{attempt}'
    plan_path = run/(revision+'-plan.json')
    write(plan_path, plan)
    (run/'sam-last-timing.json').unlink(missing_ok=True)
    started = time.perf_counter()
    with (run/(revision+'-render.log')).open('w', encoding='utf-8') as log, redirect_stdout(log), redirect_stderr(log):
        if not plan['regions']:
            render_basic(source, run, plan, revision, flat_board=flat_board)
        else:
            from layers import render
            render(source, run, plan_path, revision)
        if plan.get('pocket_fixes'):
            from pockets import replay
            replay(source, run, revision, plan)
    write(run/STATE, {'revision': revision, 'recipe': recipe,
                      'elapsed_seconds': round(time.perf_counter()-started, 3)})
    evidence_started = time.perf_counter()
    if not flat_board:
        evidence(run, revision)
    state = read(run/STATE)
    timing = {'plan_seconds':round(planning_seconds,3), 'render_seconds':state['elapsed_seconds'],
              'evidence_seconds':round(time.perf_counter()-evidence_started,3)}
    sam_timing = run/'sam-last-timing.json'
    if sam_timing.is_file():
        timing['sam_within_render'] = read(sam_timing)
        sam_timing.unlink()
    write(run/revision/'timing.json', timing)
    result = summary(run, revision)
    result['elapsed_seconds'] = read(run/STATE)['elapsed_seconds']
    return result


def render_basic(source, run, plan, revision, *, flat_board=False):
    """Same deterministic pixel functions, with the common publication/QA contract.

    Simple lettering needs Pillow/NumPy only; do not import layered/SciPy/Torch.
    """
    folder = inside_run(run, Path(revision))
    if folder.exists():
        raise ValueError('Revision already exists; use a fresh owned revision.')
    config = dict(engine.DEFAULTS, **plan['base'])
    engine.validate_config(config)
    folder.mkdir()
    write(folder/'plan.json', plan)
    rgb, old_alpha, notes = engine.read_image(source)
    bg = engine.color(plan['background']['rgb'])
    if config['method'] == 'inks':
        rgba, metrics = engine.ink_cutout(rgb, old_alpha, bg, config['inks'], config)
    elif config['method'] == 'connected':
        rgba, metrics = engine.connected_cutout(rgb, old_alpha, bg, config)
    else:
        raise ValueError('A no-region plan requires inks or connected base.')
    errors = []
    for x, y in plan['background']['known_points']:
        if not 0 <= round(x) < rgb.shape[1] or not 0 <= round(y) < rgb.shape[0]:
            raise ValueError('Known background point outside oriented source.')
        if rgba[round(y), round(x), 3] > 32:
            errors.append({'region': 'base', 'error': f'Known background point {x,y} remains opaque.'})
    if not np.any(rgba[...,3]):
        errors.append({'region': 'base', 'error': 'Output is fully transparent.'})
    Image.fromarray(rgba).save(folder/'subject.png', compress_level=1)
    Image.fromarray(rgba[...,3]).save(folder/'alpha.png', compress_level=1)
    if flat_board:
        from batch_flat import flat_evidence
        flat_evidence(folder,rgb,rgba)
    else:
        engine.inspection_images(rgb, rgba, folder, plan.get('detail_crop'))
        ImageOps.contain(Image.fromarray(rgb), (1000,1200)).save(folder/'region_overlay.jpg', quality=94)
    write(folder/'pipeline_report.json', {'schema_version': 1, 'source': str(source),
          'source_sha256': plan['source_sha256'], 'iteration': plan['iteration'],
          'candidate_sha256': digest(folder/'subject.png'), 'errors': errors, 'warnings': notes,
          'regions': {}, 'base_metrics': metrics, 'visual_review_required': True})


def review(run, decision, notes, viewed, failed):
    source, run, _ = owned(run)
    state = read(run/STATE)
    folder = inside_run(run, Path(state['revision']))
    # The caller explicitly attests actual viewing; never infer it from generated files.
    if not set(REVIEW_VIEWS).issubset(set(viewed)) or not notes.strip():
        raise ValueError('Actually inspect composites, alpha, overlay and details; supply --viewed and concrete --notes.')
    plan = read(folder/'plan.json')
    valid = {'base', 'background', 'composite'} | {r['id'] for r in plan['regions']}
    if set(failed)-valid:
        raise ValueError(f'Unknown failed region IDs: {sorted(set(failed)-valid)}')
    value = {'decision': decision, 'candidate_sha256': digest(folder/'subject.png'),
             'viewed': viewed, 'notes': notes, 'failed_regions': failed}
    path = run/(state['revision']+'-review.json')
    report = read(folder/'pipeline_report.json')
    if value['candidate_sha256'] != report.get('candidate_sha256'):
        raise ValueError('Candidate changed since rendering; its review evidence is stale.')
    if decision == 'pass' and report.get('pocket_fixes') and 'pocket_edges' not in viewed:
        raise ValueError('Inspect pocket_edges before approving repaired holes.')
    if decision == 'pass' and report['errors']:
        raise ValueError('Cannot approve numerical errors.')
    if decision == 'revise' and (not failed or report['iteration'] >= 2):
        raise ValueError('Name failed regions; at most two local revisions are allowed.')
    write(path, value)
    write(folder/'vl_review.json', value)
    return {'decision': decision, 'next': 'finish' if decision == 'pass' else 'revise' if decision == 'revise' else 'report_blocked'}


def revise(run, changes):
    source, run, _ = owned(run)
    state = read(run/STATE)
    folder = inside_run(run, Path(state['revision']))
    approval = read(folder/'vl_review.json')
    if approval['decision'] != 'revise':
        raise ValueError('A local revision requires an actual revise review.')
    failed = set(approval['failed_regions'])
    if set(changes)-failed:
        raise ValueError('Only reviewed failed regions may change.')
    plan = read(folder/'plan.json')
    if plan['iteration'] >= 2:
        raise ValueError('Two revisions exhausted; report blocked instead of blind retries.')
    for key, patch in changes.items():
        if key in ('base', 'background'):
            plan[key] = merge(plan[key], patch)
        elif key == 'composite':
            raise ValueError('Name the actual failed base/background/region to revise.')
        else:
            region = next(r for r in plan['regions'] if r['id'] == key)
            if 'kind' in patch and patch['kind'] != region['kind']:
                raise ValueError('Do not replace fur/glow treatment with an opaque restore.')
            # Short box/point edits are normalized just like first-pass recipes.
            if any(k in patch for k in ('box', 'positive', 'negative', 'targets')):
                target = deepcopy(region['selector'])
                if target.get('backend') == 'mobilesam' and len(target['targets']) == 1:
                    target['targets'][0].update({k: patch[k] for k in ('box', 'positive', 'negative') if k in patch})
                elif 'box' in patch and target.get('backend') == 'box':
                    target['box'] = patch['box']
                elif 'targets' not in patch:
                    raise ValueError('Multiple objects require an explicit selector.targets edit.')
                if 'targets' in patch:
                    target['targets'] = patch['targets']
                region['selector'] = target
                patch = {k: v for k, v in patch.items() if k not in ('box', 'positive', 'negative', 'targets')}
            replacement = merge(region, patch)
            if replacement['kind'] in ('ink', 'remove'):
                selector(replacement, replacement['kind'])
            plan['regions'][plan['regions'].index(region)] = replacement
    plan['iteration'] += 1
    plan['previous_report'] = str(folder/'pipeline_report.json')
    return render_plan(source, run, plan, f'v{plan["iteration"]+1}', state.get('recipe'))


def finish(run, output_name=None):
    started = time.perf_counter()
    source, run, _ = owned(run)
    revision = read(run/STATE)['revision']
    folder = inside_run(run, Path(revision))
    approval = read(folder/'vl_review.json')
    if approval.get('decision') != 'pass':
        raise ValueError('Only the exact visually approved candidate may be published.')
    publication = run/'publication.json'
    if publication.exists():
        result = read(publication)
        final = Path(result['output'])
        if (output_name is not None and final.name != output_name) or not final.is_file() or digest(final) != result['sha256']:
            raise ValueError('Published output changed; inspect before resuming cleanup.')
    else:
        result = publish(source, run, Path(revision)/'subject.png', True, output_name)
        result.pop('cleanup_command', None)
        result['publication_verified'] = True
        write(publication, result)
    result['revision_timings'] = {p.parent.name: read(p) for p in run.glob('v*/timing.json')}
    brief = run/'analysis'/'brief.json'
    result['inspect_seconds'] = read(brief).get('inspect_seconds') if brief.is_file() else None
    result['publish_seconds'] = round(time.perf_counter()-started,3)
    files = {}
    for path in run.rglob('*'):
        if path.is_file():
            info = path.stat()
            files[(info.st_dev,info.st_ino) if info.st_ino else path] = info.st_size
    result['scratch_bytes_before_cleanup'] = sum(files.values())
    run_start = (run/MARKER).stat().st_mtime
    cleanup_start = time.perf_counter()
    try:
        result['cleanup'] = cleanup(source, run)
    except (OSError, ValueError) as exc:
        result['cleanup_error'] = str(exc)
        result['next'] = 'Output is published; stop run users and retry finish for cleanup only.'
    result['cleanup_seconds'] = round(time.perf_counter()-cleanup_start,3)
    result['run_wall_seconds'] = round(time.time()-run_start,3)
    return result


def decide(run, revision, decision, notes, viewed, failed, worker=False):
    _, run, _ = owned(run)
    if read(run/STATE)['revision'] != revision:
        raise ValueError('Candidate revision changed; inspect the current board.')
    result = review(run, decision, notes, viewed, failed)
    return finish(run) if decision == 'pass' and not worker else result


def main():
    if sys.argv[1:2] in (['batch-sheet'], ['batch-flat'], ['batch-decide'], ['expand-flat']):
        from batch_flat import main as batch_main
        return batch_main(sys.argv[1:])
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='action', required=True)
    p = sub.add_parser('batch'); p.add_argument('inputs', nargs='+', type=Path)
    p.add_argument('--candidate-only', action='store_true')
    p = sub.add_parser('start'); p.add_argument('input', type=Path)
    p.add_argument('--candidate-only', action='store_true')
    for action in ('inspect', 'process', 'review', 'revise', 'status', 'finish', 'discard', 'details', 'decide'):
        p = sub.add_parser(action); p.add_argument('--run', required=True, type=Path)
        if action == 'process':
            mode = p.add_mutually_exclusive_group(required=True)
            mode.add_argument('--recipe', type=Path)
            mode.add_argument('--flat-reason')
            p.add_argument('--source-viewed', action='store_true')
        if action == 'revise': p.add_argument('--changes', required=True, type=Path)
        if action == 'finish': p.add_argument('--output-name')
        if action == 'details':
            mode = p.add_mutually_exclusive_group()
            mode.add_argument('--region')
            mode.add_argument('--crop', nargs=4, type=int, metavar=('X','Y','W','H'))
        if action == 'decide':
            p.add_argument('--revision', required=True)
            p.add_argument('--worker', action='store_true', help='Record review only; coordinator publishes.')
        if action in ('review','decide'):
            p.add_argument('--decision', required=True, choices=('pass', 'revise', 'blocked'))
            p.add_argument('--notes', required=True)
            p.add_argument('--viewed', required=True, nargs='+', choices=REVIEW_VIEWS+['pocket_edges'])
            p.add_argument('--failed', nargs='*', default=[])
    args = parser.parse_args()
    if args.action == 'batch': result = batch(args.inputs, args.candidate_only)
    elif args.action == 'start':
        result = batch([args.input], args.candidate_only)
        if result['jobs']:
            result = inspect(result['jobs'][0]['run'])
        else:
            result['status'] = 'error'
    elif args.action == 'inspect': result = inspect(args.run)
    elif args.action == 'process':
        _, run, _ = owned(args.run)
        recipe = read(inside_run(run, args.recipe)) if args.recipe else {'profile':'flat','reason':args.flat_reason}
        result = process(run, recipe, args.source_viewed)
    elif args.action == 'revise':
        _, run, _ = owned(args.run)
        result = revise(run, read(inside_run(run, args.changes)))
    elif args.action == 'review': result = review(args.run, args.decision, args.notes, args.viewed, args.failed)
    elif args.action == 'decide':
        result = decide(args.run,args.revision,args.decision,args.notes,args.viewed,args.failed,args.worker)
    elif args.action == 'details':
        _,run,_ = owned(args.run)
        revision = read(run/STATE)['revision']
        if args.crop:
            folder = inside_run(run,Path(revision))
            x,y,w,h = args.crop
            with Image.open(folder/'subject.png') as im:
                if min(x,y)<0 or min(w,h)<1 or x+w>im.width or y+h>im.height:
                    raise ValueError('Crop outside source.')
                box = (x,y,x+w,y+h)
                local = im.crop(box)
                rgb, _, _ = engine.read_image(Path(read(folder/'pipeline_report.json')['source']))
                samples = (Image.fromarray(rgb[y:y+h,x:x+w]),
                           engine.composite(local,(235,235,235)),engine.composite(local,(45,105,115)))
                strip = Image.new('RGB',(3*w,h))
                for i,sample in enumerate(samples):
                    strip.paste(sample,(i*w,0))
                path = folder/('crop-'+'-'.join(map(str,args.crop))+'.png')
                strip.save(path,compress_level=1)
            result = {'original_light_color':str(path)}
        else:
            result = {'paths':expand_details(run,revision,args.region)}
    elif args.action == 'finish': result = finish(args.run, args.output_name)
    elif args.action == 'discard':
        source, run, _ = owned(args.run, require_unchanged=False)
        result = cleanup(source, run)
    else:
        _, run, _ = owned(args.run)
        result = summary(run, read(run/STATE)['revision'])
    print(json.dumps(result, ensure_ascii=True, separators=(',', ':')))
    return 3 if result.get('status') == 'qa_failed' else 0


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (ValueError, OSError, KeyError) as exc:
        print(json.dumps({'status': 'error', 'error': str(exc)}, ensure_ascii=True), file=sys.stderr)
        sys.exit(2)
