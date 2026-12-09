# Git Herder promo films

`linkedin/` — 1080 × 1350 (4:5), ~35 s, LinkedIn feed. Built from a real recording of the app
(GitHub Dark, switching to GitHub Light and Spanish at the end) driven in Xvfb.

Regenerate from `linkedin/`:

```
tools/reset.sh <workdir>                              # demo repos in /tmp/code + app in Xvfb :99
python3 tools/drive.py <workdir> assets/rec/take.mp4  # record the take + click events
python3 tools/gen.py                                  # build the scenes from the events
npx hyperframes check && npx hyperframes render -o ../out/linkedin-4x5.mp4
```

Requires a release build (`cargo build --release -p git-herder`), Xvfb, xdotool and ffmpeg.
Music: "Chronos" from FreePD (CC0). Sound effects: HyperFrames bundled library.
