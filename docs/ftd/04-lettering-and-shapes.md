# FTD-04: Operaciones Geométricas y Motor Tipográfico

## 1. Álgebra Booleana y Edición de Contornos
- Implementación sobre polígonos multiparte (`geo::BooleanOps`): `Union (Soldar)`, `Difference (Frente-Fondo / Excluir)`, `Intersection (Intersecar)`, `XOR`, `Flatten (Aplanar con margen de solape)` y `Knife (corte por polilínea)`.
- **Suavizado de Curvas:** Algoritmo de ajuste de splines cúbicas (*Schneider / Kurbo*) controlado por umbral de error máximo (`Precisión` en mm).

## 2. Motor Tipográfico (`Lettering`)
- **Representación de Alfabetos:** Colección de glifos paramétricos con altura nominal, puntos de avance horizontal (*advance width*), tabla de pares de *kerning* y variantes condicionadas por rango de altura `[min_mm, max_mm]`.
- **Deformación por Línea de Base y Envolturas:** Transformación de coordenadas de glifos $(u, v)$ a lo largo de curvas paramétricas (`Línea fija`, `Arco`, `Círculo`, `Curva libre`) y mallas bilineales (*Puente*, `Banderín`, `Perspectiva`, `Rombo`) antes de generar puntadas.