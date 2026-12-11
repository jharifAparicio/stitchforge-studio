# FTD-02: Diseño Técnico de Motores de Puntada

## 1. Motor de Corrido (`run.rs`)
- Subdivisión adaptativa de curvas de Bézier mediante el criterio de flecha (*Chord Gap* $\le 0.05\text{ mm}$), respetando `min_length = 0.80 mm` y `nominal_length = 2.50 mm`.
- Variantes: `Single` (1 pasada), `Triple` (3 pasadas por segmento: $+1, -1, +1$) y `Sculpture` (alternancia de bloques A y B con longitudes y repeticiones independientes).

## 2. Motor Satén (`satin.rs`)
- **Parametrización de Rieles:** Discretización sincronizada de Riel A y Riel B usando las líneas de ángulo (*rungs*) como restricciones de correspondencia.
- **Espaciado Automático:** Interpolación lineal por tramos sobre la tabla estándar (`0.10 mm -> 0.54 mm` hasta `8.00 mm -> 0.34 mm`), multiplicada por el factor de densidad y sumando el *offset* de grosor de hilo.
- **Amontonamiento y Esquinas:**
  - *Fractional Spacing:* Muestreo de paso en $t \in [0, 1]$ (base $t = 0.33$ desde el riel exterior).
  - *Shortening:* Detección de distancia en riel interior $< \text{umbral}$ y retracción alternada en patrones de 1 a 5 puntadas.
  - *Smart Corners:* Detección de vértices con ángulo interno $<\theta_{\text{mitra}}$ (`45°`) o $<\theta_{\text{cap}}$ (`20°`) para dividir la columna en bisectriz o insertar bloque transversal.

## 3. Motor Tatami (`tatami.rs`)
- **Descomposición Monótona:** Rotación del polígono (con agujeros) por $-\alpha_{\text{puntada}}$ para alinear scanlines al eje horizontal.
- **Generación de Filas y Stagger:** Muestreo de intersecciones de scanlines cada `row_spacing` (`0.40 mm`). En cada fila $i$, las penetraciones internas se desplazan por `(i % 2 == 0 ? stagger_a : stagger_b) * stitch_length`.
- **Grafo de Sub-segmentos:** Cuando un agujero divide una scanline en múltiples intervalos, se construye un grafo de regiones conexas, se aplica un solape (`overlap = 2` filas) en las fronteras y se conectan las regiones mediante *travel runs* desplazados `1.50 mm` hacia el interior.