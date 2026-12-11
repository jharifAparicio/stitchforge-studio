# Skill: Pipeline Determinista de Generación de Puntadas

Todo generador de objetos rellenos o columnas en `core-geom` debe ejecutar este pipeline en orden estricto:

1. **Pre-procesamiento Geométrico:**
   - Aplanar curvas de Bézier (`kurbo`) a polilíneas con tolerancia de espacio de cuerda (`0.05 mm`).
   - Aplicar **Compensación de Tire (`Pull Compensation`)**: expandir el polígono perpendicularmente al ángulo de puntada local.
2. **Cálculo de Subbase (`Underlay`):**
   - Si está activo, aplicar *offset* negativo (`geo` / `kurbo`) según los márgenes `M1, M2, M3`.
   - Generar las capas configuradas (`Center Run`, `Edge Run`, `Zigzag` o `Tatami` perpendicular) antes de la cobertura.
3. **Generación de Cobertura (`Cover Stitches`):**
   - Calcular penetraciones según tipo (`Run`, `Satín` con *Auto Spacing* + *Shortening* + *Smart Corners*, o `Tatami` con *Stagger* A/B y *Overlap* entre sub-segmentos).
   - Forzar que la trayectoria inicie en `Entry` y termine en `Exit` usando corridos de desplazamiento ocultos (`Travel Run`) con margen interno (`1.50 mm`).
4. **Saneamiento Físico:**
   - Eliminar o fusionar puntadas normales `< 0.30 mm`.
   - Dividir puntadas Satén `> 7.00 mm` (*Auto Split*) o convertir en saltos (*Auto Jump*).
5. **Conectividad y Amarres:**
   - Insertar `Amarre Inicial (Tie-in)` si viene de corte/cambio de color.
   - Insertar `Amarre Final (Tie-off)` si va hacia corte/cambio de color.