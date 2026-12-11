# Especificación de Herramientas y Utilidades de Diagnóstico

Herramientas CLI y comandos disponibles en el workspace para auditar, depurar y verificar algoritmos de bordado:

## 1. Comandos de Verificación Estándar
- `cargo test -p core-geom`: Ejecuta pruebas matemáticas de geometría, offsets, scanlines y filtros de puntada.
- `cargo test -p io-formats`: Valida codificación/decodificación binaria contra archivos reales en `tests/fixtures/`.
- `cargo clippy --workspace -- -D warnings`: Auditoría estática estricta.

## 2. Inspector CLI de Archivos de Máquina (A implementar en `io-formats`)
Subcomando de diagnóstico para auditar cualquier `.DST` o `.EXP` generado por el motor:
- **Invocación:** `cargo run -p io-formats --bin stitch-inspect -- <ruta_archivo.dst>`
- **Salida esperada:**
  - Dimensiones totales (`Ancho x Alto` en mm) y bounding box (`Izquierda, Derecha, Arriba, Abajo`).
  - Conteo total de puntadas normales, saltos (`Jumps`), recortes (`Trims`) y cambios de color.
  - Auditoría de seguridad: longitud mínima detectada (alerta si `< 0.30 mm`), longitud máxima detectada (alerta si `> 12.1 mm` en `.DST`) y distancia total de hilo.

## 3. Exportador SVG de Depuración Visual (A implementar en `core-geom` / `io-formats`)
Permite inspeccionar visualmente las puntadas generadas antes de tener la interfaz gráfica completa:
- **Funcionalidad:** Renderiza en un `.svg` los límites vectoriales (en gris), el *Underlay* (en azul tenue), las puntadas de cobertura (en rojo/negro), los puntos de penetración de aguja (círculos de `0.15 mm`) y los saltos/conectores (líneas punteadas verdes).