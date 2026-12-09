# Git Herder — LinkedIn promo (1080×1350, 4:5, ~35–45 s)

Fuente de las afirmaciones: README.md. Pantallas reales: docs/site/public/images/ (+ grabaciones en Xvfb como en md-view-rs/promo-film/linkedin/tools si hacen falta interacciones).

## A. «El rebaño» (recomendada — tiene una situación que todo dev reconoce)
Device: life before/after · Form: split screen to one.
Ves 12 terminales en mosaico, cada una con `git status` / `git fetch` en otro repo, desbordándose; todas colapsan en la barra lateral de Git Herder con sus badges ↑↓.
- 0–2 s: mosaico 3×4 de terminales reales escupiendo `git status`, texto grande «12 repos. 12 terminales.»
- Beats: caos de terminales → colapso en la sidebar («Todos tus repos, una ventana») → grafo de commits (punch-in en lanes y badges) → staging por línea + aviso de secreto en commit box → «Una cola. Nunca 40 procesos git» → undo journal salva un reset → temas/idiomas en barrido → end card: logo + `Descarga · Linux · Windows · macOS`.
- Look: fondo del tema oscuro de la app, tipografía Inter grande, acento = color de rama del grafo.
- Sonido: música CC0 con pulso medio, clicks/whoosh en cada acción.

## B. «Un commit viaja»
Device: one object across the app · Form: one continuous take.
Un mismo cambio (una línea en un archivo) recorre la app: diff → stage de esa línea → commit → aparece como nodo en el grafo → push con badge que baja a 0. La cámara nunca corta; viaja de panel en panel.
- 0–2 s: una línea roja/verde del diff a pantalla completa, cursor grande encima.
- Beats: diff → stage línea → commit (avisos) → nodo en el grafo → push → zoom-out a la ventana entera con 20 repos → end card.
- Look: tema GitHub light, cámara sobre la captura real a 1.6–2×.
- Sonido: un solo tema ambiental, tick suave en cada paso.

## C. «Nunca pierdas trabajo» (la arriesgada)
Device: the feature as the hook · Form: match cuts.
Abre con un `reset --hard` destructivo y archivos desapareciendo; corte: Git Herder pide confirmación, el undo journal lo devuelve todo. Luego match cuts en el nodo del grafo → badge → círculo del logo, mostrando seguridad: repos no confiables, sin telemetría, tu ~/.gitconfig intacto.
- 0–2 s: «git reset --hard» en tipografía gigante, los archivos se borran.
- Beats: pérdida → confirmación + undo → trust de repos → sin telemetría → firma GPG/SSH respetada → end card.
- Look: alto contraste, rojo como único acento hasta el rescate en verde.
- Sonido: tensión baja → resolución.
