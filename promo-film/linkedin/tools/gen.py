#!/usr/bin/env python3
"""Generate the LinkedIn film (1080x1350) from assets/rec/take.mp4 and its events."""
import json, os
os.chdir(os.path.join(os.path.dirname(__file__), '..'))
W, H, TOP = 1080, 1350, 420
EV = json.load(open('assets/rec/take.mp4.events.json'))
BG, INK, ACC = '#0D1117', '#F0F6FC', '#2DD4BF'
HEAD = f'''<template>
  <style>
    #root {{ position:absolute; inset:0; background:{BG}; overflow:hidden; font-family:Inter, sans-serif; color:{INK}; }}
    .t {{ position:absolute; left:72px; top:92px; width:936px; font-size:84px; font-weight:800; letter-spacing:-0.03em; line-height:1.02; }}
    .t .w {{ display:inline-block; }}
    .t .a {{ color:{ACC}; }}
    .sub {{ position:absolute; left:72px; top:290px; width:936px; font-size:34px; font-weight:500; line-height:1.25; color:#9FB0C3; }}
    .view {{ position:absolute; left:0; top:{TOP}px; width:{W}px; height:{H-TOP}px; overflow:hidden; background:#0D1117; }}
    .cam {{ position:absolute; left:0; top:0; width:1800px; height:1124px; transform-origin:0 0; }}
    .cam video {{ position:absolute; left:0; top:0; width:1800px; height:1124px; }}
    .ring {{ position:absolute; width:64px; height:64px; margin:-32px 0 0 -32px; border:5px solid {ACC}; border-radius:50%; opacity:0; }}
  </style>
'''
def words(text):
    out = []
    for w in text.split():
        cls = 'w a' if w.startswith('*') else 'w'
        out.append(f'<span class="{cls}">{w.strip("*")}&nbsp;</span>')
    return ''.join(out)
def scene(cid, body, js):
    return HEAD + f'''  <div id="root" data-composition-id="{cid}" data-width="{W}" data-height="{H}" data-layout-allow-overflow data-layout-allow-overlap>
{body}  </div>
  <script>
    const tl = gsap.timeline({{ paused: true }});
{js}    window.__timelines["{cid}"] = tl;
  </script>
</template>
'''
def ev(label): return next(e for e in EV if e['label'] == label)

def shot(cid, dur, ms, title, sub, cam, moves=(), rings=(), extra_body='', extra_js=''):
    """cam=(x,y,scale) of the crop's top-left in take pixels; moves=[(t,x,y,s,d)]; rings=[label]"""
    x0, y0, s = cam
    body = f'    <div class="t" id="{cid}-t">{words(title)}</div>\n'
    if sub: body += f'    <div class="sub" id="{cid}-s">{sub}</div>\n'
    body += f'    <div class="view" id="{cid}-v"><div class="cam" id="{cid}-cam">\n'
    body += f'      <video id="{cid}-vid" class="clip" data-start="0" data-duration="{dur}" data-media-start="{ms}" data-track-index="1" muted playsinline src="assets/rec/take.mp4"></video>\n'
    for i, r in enumerate(()):
        e = ev(r); body += f'      <div class="ring" id="{cid}-r{i}" style="left:{e["x"]}px; top:{e["y"]}px"></div>\n'
    body += '    </div></div>\n' + extra_body
    js = f'    tl.set("#{cid}-cam", {{ x:{-x0*s}, y:{-y0*s}, scale:{s} }}, 0);\n'
    js += f'    tl.from("#{cid}-v", {{ yPercent:100, duration:0.5, ease:"expo.out" }}, 0);\n'
    js += f'    tl.from("#{cid}-t .w", {{ y:50, opacity:0, duration:0.4, ease:"power3.out", stagger:0.06 }}, 0.12);\n'
    if sub: js += f'    tl.from("#{cid}-s", {{ opacity:0, duration:0.4 }}, 0.6);\n'
    for (t, x, y, sc, d) in moves:
        js += f'    tl.to("#{cid}-cam", {{ x:{-x*sc}, y:{-y*sc}, scale:{sc}, duration:{d}, ease:"power3.inOut" }}, {t});\n'
    for i, r in enumerate(()):
        t = round(ev(r)['t'] - ms, 3)
        js += f'    tl.fromTo("#{cid}-r{i}", {{ scale:0.4, opacity:1 }}, {{ scale:1.6, opacity:0, duration:0.5, ease:"power2.out" }}, {t});\n'
    return scene(cid, body + '', js + extra_js)

files = {}
# S1 hook: twelve terminals
repos = [("api-gateway","nothing to commit, working tree clean"),("web-app","modified:   src/lib.rs"),("billing","ahead of 'origin/main' by 2 commits"),("auth-service","behind 'origin/main' by 1 commit"),("mobile-app","have diverged: 1 and 1"),("docs-site","modified:   README.md"),("infra","Untracked files: .env.production"),("data-pipeline","You have unmerged paths."),("search","nothing to commit"),("notifications","nothing to commit"),("design-system","nothing to commit"),("cli","nothing to commit")]
tiles = ''
for i, (n, s) in enumerate(repos):
    r, c = divmod(i, 3); x = 36 + c*344; y = 420 + r*226
    tiles += f'    <div class="term" id="term{i}" style="left:{x}px; top:{y}px"><div class="bar"></div><div class="tx"><b>~/{n} $</b> git status<br>{s}<br><b>~/{n} $</b> git fetch</div></div>\n'
css1 = '''  <style>
    .term { position:absolute; width:320px; height:206px; background:#161B22; border:1px solid #30363D; border-radius:14px; overflow:hidden; }
    .term .bar { height:26px; background:#21262D; }
    .term .tx { padding:14px; font-family:"JetBrains Mono", monospace; font-size:19px; line-height:1.5; color:#C9D1D9; white-space:nowrap; }
    .term b { color:#2DD4BF; font-weight:700; }
  </style>
'''
js1 = '    tl.from("#t1b .w", { y:50, opacity:0, duration:0.4, ease:"power3.out", stagger:0.06 }, 0.9);\n'
js1 += '    tl.from(".term .tx", { opacity:0.2, duration:0.25, stagger:{ each:0.08, from:"random" } }, 0.1);\n'
js1 += '    tl.to(".term", { x:(i)=>[-8,7,-5,10,-7,5][i%6], y:(i)=>[5,-7,8,-5,7,-8][i%6], duration:0.08, ease:"none", repeat:9, yoyo:true }, 1.8);\n'
js1 += '    tl.to(".term", { scale:0.2, opacity:0, x:(i)=>-(i%3)*344, y:(i)=>-Math.floor(i/3)*226, duration:0.5, ease:"power3.in", stagger:0.02, transformOrigin:"0 0" }, 3.3);\n'
js1 += '    tl.to("#t1a, #t1b", { opacity:0, duration:0.25 }, 3.55);\n'
b1 = f'    <div class="t" id="t1a">{words("12 repos.")}</div>\n    <div class="t" id="t1b" style="top:184px">{words("12 *terminals.")}</div>\n' + tiles + '    <div data-layout-allow-overflow></div>\n'
files['s1-herd'] = ('herd', 3.9, scene('herd', b1, js1).replace('<template>\n', '<template>\n' + css1, 1))

def win(a, b, pre, post):
    ms = round(ev(a)['t'] - pre, 3); return ms, round(ev(b)['t'] + post - ms, 3)
MS = {}
def S(key, cid, a, b, pre, post, title, sub, cam, moves_rel=()):
    ms, d = win(a, b, pre, post); MS[cid] = ms
    moves = [(round(ev(l)['t'] - ms + dt, 3), x, y, sc, du) for (l, dt, x, y, sc, du) in moves_rel]
    files[key] = (cid, d, shot(cid, d, ms, title, sub, cam, moves=moves))
adds = [e for e in EV if e['label'] == 'add']
EV.append(dict(t=adds[0]['t'], label='first-add', x=0, y=0)); EV.append(dict(t=adds[-1]['t'], label='last-add', x=0, y=0))
S('s2-window', 'window', 'first-add', 'last-add', 0.3, 0.9, 'One window. *Every repo.', 'Each one with its branch, changes and sync state.', (0, 40, 1.42))
S('s3-fetch', 'fetch', 'menu-repo', 'fetch-all', 0.6, 2.2, 'Fetch all. *One click.', 'Every Git command runs through one queue.', (0, 0, 1.42))
S('s4-graph', 'graph', 'open-web-app', 'ctx-menu', 0.5, 1.4, 'Every branch, *one graph.', 'Checkout, merge, rebase, cherry-pick, revert.', (290, 40, 1.317))
S('s5-commit', 'commit', 'open-diff', 'commit', 0.4, 0.8, 'Stage. Write. *Commit.', None, (1110, 80, 1.565))
S('s6-undo', 'undo', 'menu-repo2', 'confirm-undo', 0.4, 0.8, 'Undo the *last operation.', 'Destructive steps ask first, and are journaled.', (100, 0, 1.333), [('undo', -0.1, 330, 200, 1.333, 0.4)])
S('s7-secret', 'secret', 'stage-env', 'commit2', 0.5, 1.9, 'It catches *secrets before they ship.', None, (1110, 80, 1.565), [('commit2', 0.1, 0, 0, 1.333, 0.45)])
# S8 dark -> light: full window, ground flips with the app
ms8, d8 = win('menu-view', 'espanol', 0.6, 1.3); MS['theme'] = ms8
s8 = shot('theme', d8, ms8, 'Dark or light. *English or Spanish.', None, (0, 0, 1.15), rings=['menu-view', 'light', 'menu-view2', 'espanol'])
t_light = round(ev('light')['t'] - ms8, 3)
s8 = s8.replace('    window.__timelines', f'    tl.to("#root", {{ backgroundColor:"#FFFFFF", color:"#1F2328", duration:0.35 }}, {t_light + 0.1});\n    tl.to("#theme-v", {{ backgroundColor:"#FFFFFF", duration:0.35 }}, {t_light + 0.1});\n    window.__timelines')
files['s8-theme'] = ('theme', d8, s8)
b9 = '''    <img id="logo" src="assets/img/git-herder.svg" alt="Git Herder logo" style="position:absolute; left:400px; top:330px; width:280px; height:280px" />
    <div id="name" style="position:absolute; left:0; top:640px; width:1080px; text-align:center; font-size:110px; font-weight:800; letter-spacing:-0.04em; color:#1F2328">Git Herder</div>
    <div id="tag" style="position:absolute; left:0; top:780px; width:1080px; text-align:center; font-size:38px; font-weight:500; color:#57606A">Free &amp; open source · Linux · Windows · macOS</div>
    <div id="cta" style="position:absolute; left:120px; top:890px; width:840px; height:96px; border-radius:16px; background:#0D9488; color:#fff; font-size:34px; font-weight:700; text-align:center; line-height:96px">github.com/jigonzalez930209/git-herder</div>
'''
j9 = '''    tl.from("#logo", { scale:0, rotation:-25, duration:0.7, ease:"back.out(1.8)", transformOrigin:"50% 50%" }, 0.15);
    tl.from("#name", { clipPath:"inset(0 100% 0 0)", duration:0.6, ease:"power3.out" }, 0.7);
    tl.from("#tag", { opacity:0, y:20, duration:0.4, ease:"power2.out" }, 1.15);
    tl.from("#cta", { scaleX:0, duration:0.45, ease:"expo.out", transformOrigin:"50% 50%" }, 1.45);
'''
files['s9-end'] = ('end', 4.5, scene('end', b9, j9).replace(f'background:{BG};', 'background:#FFFFFF;', 1))

hosts = ''; t = 0; starts = {}
for f, (cid, d, html) in files.items():
    open(f'compositions/{f}.html', 'w').write(html)
    hosts += f'      <div id="h-{cid}" data-composition-id="{cid}" data-composition-src="compositions/{f}.html" data-start="{round(t,3)}" data-duration="{d}" data-track-index="0" data-track-kind="graphics" data-width="{W}" data-height="{H}"></div>\n'
    starts[cid] = t; t += d
T = round(t, 3)
def at(cid, label, ms): return round(starts[cid] + ev(label)['t'] - ms + 0.03, 3)
sfx = [('key1','key-press',0.35,0.4,0.3), ('key2','key-press',1.0,0.4,0.3)]
sfx += [('wh%d'%i, ['whoosh-short','whoosh','whoosh-short','whoosh-cinematic'][i%4], round(starts[c]-0.05,3), 0.57 if i%4!=3 else 1.2, 0.3) for i,c in enumerate(['window','fetch','graph','commit','undo','secret','theme','end'])]
for i,(c,l) in enumerate([('fetch','fetch-all'),('graph','ctx-menu'),('commit','stage'),('commit','commit'),('undo','confirm-undo'),('secret','commit2'),('theme','light'),('theme','espanol')]):
    ms = MS[c]
    sfx.append(('ck%d'%i,'click',at(c,l,ms),0.37,0.5))
sfx.append(('pop-secret','pop',at('secret','commit2',MS['secret'])+0.4,0.72,0.5))
sfx.append(('riser','riser',round(starts['end']-1.6,3),2.0,0.35))
sfx.append(('impact','impact-bass-1',round(starts['end']+0.2,3),2.0,0.55))
au = ''.join(f'      <audio id="sfx-{i}" class="clip" data-start="{s}" data-duration="{d}" data-track-index="{12+k}" data-volume="{v}" src="assets/sfx/{f}.mp3"></audio>\n' for k,(i,f,s,d,v) in enumerate(sfx))
idx = f'''<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <meta name="viewport" content="width={W}, height={H}" />
    <script src="https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/gsap.min.js"></script>
    <style>
      @font-face {{ font-family:"JetBrains Mono"; src:url("assets/fonts/JetBrainsMono-400.woff2"); font-weight:400; }}
      @font-face {{ font-family:"JetBrains Mono"; src:url("assets/fonts/JetBrainsMono-700.woff2"); font-weight:700; }}
      * {{ margin:0; padding:0; box-sizing:border-box; }}
      html, body {{ width:{W}px; height:{H}px; overflow:hidden; background:{BG}; }}
      #root {{ position:relative; width:{W}px; height:{H}px; overflow:hidden; background:{BG}; }}
    </style>
  </head>
  <body>
    <div id="root" data-composition-id="main" data-start="0" data-duration="{T}" data-width="{W}" data-height="{H}">
{hosts}      <audio id="music" class="clip" data-start="0" data-duration="{T}" data-media-start="0.125" data-track-index="10" data-volume="0.7" data-fade-out="2.5" src="assets/audio/chronos.mp3"></audio>
{au}    </div>
    <script>
      window.__timelines["main"] = gsap.timeline({{ paused: true }});
    </script>
  </body>
</html>
'''
open('index.html', 'w').write(idx)
print('total', T)
