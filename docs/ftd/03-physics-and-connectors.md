# FTD-03: Física de Compensación y Conectividad

## 1. Compensación de Tire (`Pull Compensation`)
- Desplazamiento de los vértices del contorno a lo largo de la proyección del vector unitario de dirección de puntada $\vec{u}_{\text{stitch}}$ por una magnitud $\pm d_{\text{pull}}$ (`0.20 mm` – `0.40 mm`).

## 2. Generador de Refuerzos (`underlay.rs`)
- Cálculo de polígono erosionado mediante *offset* negativo (`M1, M2, M3`).
- Ejecución de hasta 2 capas secuenciales antes de la cobertura:
  - *Center Run:* Eje medial de columnas estrechas.
  - *Edge Run:* Contorno cerrado erosionado.
  - *Zigzag / Doble Zigzag:* Pasadas alternas abiertas (`espaciado 2.0–4.0 mm`).
  - *Tatami Underlay:* Relleno abierto (`espaciado 2.0–3.0 mm`) con ángulo $\alpha_{\text{cover}} + 90^\circ$.

## 3. Conectividad, Amarres y Ramificación (`routing.rs`)
- **Tie-in / Tie-off:** Micro-puntadas de `0.8–1.0 mm` ejecutadas al inicio/fin del objeto según los 3 métodos geométricos estándar.
- **Closest Join:** Optimización local de pares `(Exit_i, Entry_{i+1})` minimizando distancia euclidiana.
- **Auto-Branching:** Dado un conjunto de objetos del mismo color, construcción de un grafo no dirigido donde las aristas representan adyacencia o distancia mínima, resolviendo un recorrido euleriano/TSP aproximado con inserción automática de *travel runs* ocultos.