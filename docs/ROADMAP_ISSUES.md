# Plan de Hitos (Milestones) e Issues — StitchForge Studio

Este documento define la hoja de ruta incremental del proyecto. Cada **Milestone** representa un entregable funcional verificable, y cada **Issue** corresponde a una rama `feature/<id>-<slug>` en GitFlow.

---

## Milestone 1: `v0.1.0-alpha` — Núcleo de Datos, Parser `.DST` y Auditoría CLI
**Objetivo:** Leer, auditar y escribir archivos reales de máquina (`.DST` / `.EXP`) con precisión de décima de milímetro y exportar trazados de depuración SVG sin necesidad de interfaz gráfica aún.

- **Issue #4: Estructuras base de puntadas, unidades y validación física en `core-geom`**
  - **Rama:** `feature/01-core-stitch-structs`
  - **Scope:** `core-geom`
  - **Tareas:** Definir `Point2D` / `Vec2D` en mm (`10 puntos = 1 mm`), `StitchCommand` (`Stitch`, `Jump`, `Trim`, `ColorChange`, `Stop`, `End`), `MachineLimits` (`12.1 mm` Tajima, `12.7 mm` binario, `0.30 mm` mínima) y filtro saneador de puntadas cortas / división de saltos largos.
  - **Criterio de aceptación:** Tests unitarios que verifiquen que ninguna puntada normal `< 0.30 mm` sobrevive y que un salto de `25 mm` se divide en 3 saltos $\le 12.1\text{ mm}$.

- **Issue #5: Parser y Escritor Binario Tajima `.DST` en `io-formats`**
  - **Rama:** `feature/02-dst-parser-writer`
  - **Scope:** `io-formats`
  - **Tareas:** Decodificar cabecera ASCII de 512 bytes y tripletes ternarios balanceados; implementar escritor `.DST` con generación automática de estadísticas de cabecera (`LA`, `ST`, `CO`, `+X`, `-X`, `+Y`, `-Y`) y traducción de `Trim` a secuencia de saltos.
  - **Criterio de aceptación:** Prueba *round-trip* con un archivo `.DST` real en `tests/fixtures/` conservando exactamente el conteo de puntadas, colores y extensión en mm.

- **Issue #6: Herramienta CLI `stitch-inspect` y Exportador SVG de Depuración**
  - **Rama:** `feature/03-cli-inspector-svg-debug`
  - **Scope:** `io-formats`
  - **Tareas:** Crear binario CLI que audite un `.DST` (puntadas, recortes, saltos, longitud mín/máx, metraje de hilo) y exporte un `.svg` visualizando puntadas, penetraciones de aguja y saltos.
  - **Criterio de aceptación:** Ejecutar `cargo run -p io-formats --bin stitch-inspect -- tests/fixtures/sample.dst` y generar un `.svg` verificable en navegador.

---

## Milestone 2: `v0.2.0-alpha` — Motores de Puntada Base (`Run`, `Satin`, `Tatami`)
**Objetivo:** Generar bordados reales desde vectores cerrados y abiertos con calidad de taller, probables directamente en bastidor.

- **Issue #7: Motor de Corrido (`Run`, `Triple Run`, `Sculpture Run`) con control de cuerda**
  - **Rama:** `feature/04-run-stitch-engine`
  - **Scope:** `core-geom`
  - **Tareas:** Subdivisión de curvas Bézier (`kurbo`) respetando *Chord Gap* (`0.05–0.07 mm`) y longitud mínima (`0.80 mm`), repeticiones triples (`+1, -1, +1`) y alternancia escultura (`A/B`).
  - **Criterio de aceptación:** Curvas cerradas de radio `2 mm` mantienen suavidad sin puntadas `< 0.80 mm` y exportan a `.DST` bordable.

- **Issue #8: Motor de Columna Satén (`Plumetís`) con *Auto Spacing* y *Auto Split***
  - **Rama:** `feature/05-satin-column-engine`
  - **Scope:** `core-geom`
  - **Tareas:** Interpolación entre rieles A/B usando líneas de dirección (*rungs*), tabla de *Auto Spacing* (`0.10 mm -> 0.54 mm` hasta `8.00 mm -> 0.34 mm`), offset por grosor de hilo (Denier 30–100) y división automática (`Auto Split > 7.00 mm`).
  - **Criterio de aceptación:** Columna de ancho variable (`1 mm` a `10 mm`) ajusta densidad dinámicamente y divide puntadas `> 7.00 mm` sin surcos lineales.

- **Issue #9: Optimización de Curvas y Esquinas en Satén (*Shortening* y *Smart Corners*)**
  - **Rama:** `feature/06-satin-corners-shortening`
  - **Scope:** `core-geom`
  - **Tareas:** Implementar *Espaciado Fraccional* (`0.33`), *Acortamiento de puntada* (1 a 5 puntadas escalonadas cuando el radio interior se comprime) y *Esquinas Inteligentes* (`Mitra < 45°` y `Gorra/Cap < 20°`).
  - **Criterio de aceptación:** Esquina aguda de `30°` en Satén de `4 mm` reduce penetraciones internas en al menos 30% frente al trazado sin optimización.

- **Issue #10: Motor de Relleno Tatami con *Stagger*, Agujeros Internos y *Overlap***
  - **Rama:** `feature/07-tatami-fill-engine`
  - **Scope:** `core-geom`
  - **Tareas:** Rotación por ángulo de puntada, *scanlines* cada `0.40 mm`, fracciones de desplazamiento `A/B` (`0.25 / 0.25`), soporte de polígonos con agujeros internos, traslape de `2` filas entre sub-segmentos y *travel runs* ocultos con margen de `1.50 mm`.
  - **Criterio de aceptación:** Polígono complejo con hueco central (ej. letra 'O' o escudo) se rellena sin saltos visibles por encima del tejido.

---

## Milestone 3: `v0.3.0-beta` — Física de Compensación, Conectores y Formato Nativo `.stf`
**Objetivo:** Garantizar estabilidad estructural en tela real (cero fruncidos ni descosidos) y persistencia completa del árbol vectorial paramétrico.

- **Issue #11: Generador de Refuerzos (`Underlay`) y Compensación de Tire (`Pull Comp`)**
  - **Rama:** `feature/08-underlay-pull-compensation`
  - **Scope:** `core-geom`
  - **Tareas:** Expansión perpendicular por *Pull Compensation* (`0.20–0.40 mm`); offsets negativos (`M1, M2, M3`) para capas de refuerzo (`Center Run`, `Edge Run`, `Zigzag`, `Tatami` perpendicular a `90°`).
  - **Criterio de aceptación:** El *Underlay* se emite antes que la cobertura y queda contenido dentro del margen configurado sin asomar por el borde.

- **Issue #12: Amarres (`Tie-in` / `Tie-off`), *Closest Join* y Ramificación (`Auto-Branching`)**
  - **Rama:** `feature/09-connectors-and-branching`
  - **Scope:** `core-geom`
  - **Tareas:** Amarres iniciales (4 puntadas) y finales (3 métodos), cálculo de *Juntura más cercana* entre objetos consecutivos y grafo de *Auto-Branching* para minimizar cortes en grupos del mismo color.
  - **Criterio de aceptación:** Un grupo de 5 columnas paralelas ramificadas se cose con un único punto de entrada/salida y cero recortes intermedios.

- **Issue #13: Formato Nativo Paramétrico `.stf` ("Grado A") y Perfiles de Tela (`Auto Fabric`)**
  - **Rama:** `feature/10-native-stf-and-fabrics`
  - **Scope:** `core-geom`, `io-formats`
  - **Tareas:** Serialización binaria `.stf` (`serde` + `bincode`) con árbol de objetos, ángulos, `Colorways` y caché de puntadas; herencia en 3 capas (`Plantilla -> Perfil de Tela -> Objeto`).
  - **Criterio de aceptación:** Guardar un diseño `.stf`, reabrirlo, escalarlo al `150%` y regenerar puntadas manteniendo densidad constante de `0.40 mm`.

---

## Milestone 4: `v0.4.0-beta` — Interfaz Nativa Ágil Estilo Wilcom (`studio-ui`)
**Objetivo:** Entregar un estudio de escritorio limpio, rápido y operable por atajos de teclado para digitalización en producción.

- **Issue #14: Lienzo 2D/3D de Alto Rendimiento (`wgpu`) y Navegación de Taller**
  - **Rama:** `feature/11-canvas-viewport-renderer`
  - **Scope:** `studio-ui`
  - **Tareas:** Cámara 2D en milímetros (zoom centrado en cursor, paneo, cuadrícula, regla, herramienta Medir `M`), carga de imagen de fondo atenuada (`D`), vista técnica de puntadas/penetraciones (`.`) y simulación 3D de hilo (`T` TrueView) + reproductor de secuencia (`Shift+R`).
  - **Criterio de aceptación:** Renderizado fluido ($\ge 60\text{ FPS}$) con diseños de `50,000` puntadas en Linux.

- **Issue #15: Máquina de Estados de Digitalización Rápida y Herramienta `Reshape` (`H`)**
  - **Rama:** `feature/12-digitizing-fsm-and-reshape`
  - **Scope:** `studio-ui`
  - **Tareas:** Trazado con clic izquierdo (esquina), clic derecho (curva), `Ctrl` (`15°`), `Retroceso`, `Enter` (cerrar y generar `G`), atajos `F2–F9` y modo `Reshape` unificado sobre nodos, manejadores Bézier, ángulos y puntos `Entry/Exit`.
  - **Criterio de aceptación:** Digitalizar un logotipo completo de 3 colores usando exclusivamente atajos y ratón, exportarlo a `.DST` y probarlo en máquina.

- **Issue #16: Paneles Contextuales Limpios (`Propiedades`, `Lista Color-Objeto`, `Aros`)**
  - **Rama:** `feature/13-contextual-panels-and-hoops`
  - **Scope:** `studio-ui`
  - **Tareas:** Panel acoplable de propiedades del objeto seleccionado, `Lista Color-Objeto` (reordenar, ocultar, bloquear, agrupar), barra de paleta de colores y gestor de bastidores (`Aro Automático` e `Inicio/Fin Automáticos`).
  - **Criterio de aceptación:** Cambiar densidad o tipo de puntada desde el panel regenera el objeto en hilo secundario en `< 10 ms` sin congelar el cursor.

---

## Milestone 5: `v1.0.0` — Copiloto Adaptativo Local (`smart-assist`), Tipografía y Release Público
**Objetivo:** Integrar el aprendizaje continuo local que adapta parámetros al estilo del diseñador, añadir motor de letras y lanzar la primera versión estable open source.

- **Issue #17: Base de Datos SQLite y Extractor de Características Geométricas**
  - **Rama:** `feature/14-copilot-sqlite-feature-extractor`
  - **Scope:** `core-geom`, `smart-assist`
  - **Tareas:** Implementar cálculo de métricas (`area`, `perimeter`, `min/avg/max_width`, `max_curvature`, `hole_count`) y esquema SQLite local para registrar sesiones de diseño guardadas.
  - **Criterio de aceptación:** Al guardar un `.stf`, se registran los vectores de características y ajustes confirmados en SQLite local sin impacto perceptible en tiempo de guardado.

- **Issue #18: Motor de Inferencia Incremental y *Ghost Preview* en Lienzo**
  - **Rama:** `feature/15-copilot-incremental-predictor-hud`
  - **Scope:** `smart-assist`, `studio-ui`
  - **Tareas:** Combinar *priors* físicos deterministas con regresores locales entrenados en segundo plano; mostrar sugerencia visual tenue (*Ghost Preview*) aplicable con `Tab` y alertas discretas de auditoría de densidad.
  - **Criterio de aceptación:** Tras guardar 15 diseños en un perfil de tela (ej. gorra o piqué), el copiloto sugiere automáticamente el *Pull Comp* y *Underlay* habituales del usuario acotados por los guardrails físicos.

- **Issue #19: Motor Tipográfico (`Lettering`), Operaciones Booleanas y Release `v1.0.0`**
  - **Rama:** `feature/16-lettering-booleans-release`
  - **Scope:** `core-geom`, `studio-ui`
  - **Tareas:** Operaciones booleanas (`Soldar`, `Aplanar`, `Excluir`, `Cuchillo`, `Eliminar traslapes`), glifos escalables con líneas de base (recta, arco, círculo), *kerning*, refuerzo por forma según altura y documentación pública (`README.md`, `CONTRIBUTING.md`, licencia).
  - **Criterio de aceptación:** Fusión de `release/v1.0.0` a `main`, generación de binarios nativos Linux/Windows y prueba real de bordado de validación completa.