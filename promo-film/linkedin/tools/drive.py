#!/usr/bin/env python3
"""Drive Git Herder in Xvfb :99 and record one continuous take.
Usage: drive.py <workdir> <out.mp4> [--dry]   (writes <out>.events.json with t, label, x, y)"""
import json, subprocess as sp, sys, time, os
W, OUT = sys.argv[1], sys.argv[2]; DRY = '--dry' in sys.argv
ENV = dict(os.environ, DISPLAY=':99')
APP = dict(ENV, GIT_HERDER_CONFIG_DIR=f'{W}/cfg', GIT_HERDER_INSTANCE='-promo', XDG_RUNTIME_DIR=f'{W}/rt', GIT_CONFIG_GLOBAL='/dev/null')
BIN = os.path.join(os.path.dirname(__file__), '../../../target/release/git-herder')
ev = []; t0 = None; pos = [900, 600]
def x(*a): sp.run(['xdotool', *map(str, a)], env=ENV, check=False)
def now(): return round(time.time() - t0, 3)
def mark(label, **k): ev.append(dict(t=now(), label=label, x=pos[0], y=pos[1], **k))
def shot(name):
    if DRY: sp.run(['ffmpeg','-loglevel','error','-y','-f','x11grab','-video_size','1800x1124','-i',':99','-frames:v','1',f'{W}/dry-{name}.png'])
def glide(tx, ty, dur=0.3):
    n = max(8, int(dur*60)); sx, sy = pos
    for i in range(1, n+1):
        p = i/n; e = p*p*(3-2*p)
        x('mousemove', int(sx+(tx-sx)*e), int(sy+(ty-sy)*e)); time.sleep(dur/n)
    pos[:] = [tx, ty]
def click(tx, ty, label, btn=1, dur=0.3):
    glide(tx, ty, dur); time.sleep(0.06); x('click', btn); mark(label)
def typ(text, label):
    x('windowfocus', WIN); mark(label, text=text); x('type', '--delay', 40, text)
def wait(s): time.sleep(s)
def add(name):
    sp.run([BIN, f'/tmp/code/repos/{name}'], env=APP, stdout=sp.DEVNULL, stderr=sp.DEVNULL); mark('add', repo=name)

WIN = sp.run(['xdotool','search','--name','Git Herder'], env=ENV, capture_output=True, text=True).stdout.split()[0]
sp.run(['xsetroot','-cursor_name','left_ptr'], env=ENV)
x('mousemove', *pos)
rec = None
if not DRY:
    rec = sp.Popen(['ffmpeg','-loglevel','error','-y','-f','x11grab','-framerate','30','-draw_mouse','1','-video_size','1800x1124','-i',':99',
                    '-c:v','libx264','-preset','veryfast','-crf','14','-pix_fmt','yuv420p',OUT], stdin=sp.PIPE)
t0 = time.time(); wait(0.5); mark('start')
# 1. the herd arrives
for n in ['web-app','billing','auth-service','mobile-app','docs-site','infra','data-pipeline','search','notifications','design-system','cli']:
    add(n); wait(0.12)
wait(0.75); shot('herd')
# 2. fetch all reveals upstream work
click(137, 19, 'menu-repo'); wait(0.3); click(137, 300, 'fetch-all'); wait(2.4); shot('fetch')
# 3. graph
click(60, 260, 'open-web-app'); wait(0.8)
click(600, 310, 'ctx-menu', btn=3); wait(1.1); shot('ctx')
click(1000, 900, 'dismiss'); wait(0.3)
# 4. diff, stage, commit
click(1430, 174, 'open-diff'); wait(0.8); shot('diff')
click(1717, 174, 'stage'); wait(0.5)
click(1430, 300, 'focus-msg'); typ('feat: cache sums', 'type-msg'); wait(0.3)
click(1183, 421, 'commit'); wait(1.0); shot('committed')
# 5. undo
click(137, 19, 'menu-repo2'); wait(0.3); click(175, 190, 'undo'); wait(0.6); shot('undo')
click(1035, 603, 'confirm-undo'); wait(0.9)
# 6. secret guard
click(60, 505, 'open-infra'); wait(0.7)
click(1717, 174, 'stage-env'); wait(0.4)
click(1430, 240, 'focus-msg2'); typ('chore: prod config', 'type-msg2'); wait(0.25)
click(1183, 355, 'commit2'); wait(1.5); shot('secret')
click(71, 282, 'cancel'); wait(0.4)
# 7. themes + language
click(211, 19, 'menu-view'); wait(0.35); shot('viewmenu')
click(230, 143, 'light'); wait(0.8); shot('light')
click(211, 19, 'menu-view2'); wait(0.35); click(230, 426, 'espanol'); wait(1.0); shot('es')
mark('end')
if rec: rec.communicate(b'q')
json.dump(ev, open(OUT + '.events.json', 'w'), indent=1)
print(json.dumps(ev))
