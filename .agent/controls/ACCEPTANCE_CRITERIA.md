# Criterios de Aceptación (Definition of Done)

Ningún módulo, PR o funcionalidad se considera terminado hasta cumplir todos los puntos aplicables de esta lista:

## 1. Calidad de Código y Compilación
- [ ] `cargo check --workspace` pasa sin errores ni warnings.
- [ ] `cargo clippy --workspace -- -D warnings` pasa limpio.
- [ ] `cargo test --workspace` ejecuta y aprueba el 100% de las pruebas unitarias y de integración.
- [ ] Cero usos de `.unwrap()` o `.expect()` en `core-geom`, `io-formats` y `smart-assist`.

## 2. Validación de Formatos de Máquina (`io-formats`)
- [ ] **Round-trip `.DST` / `.EXP`:** Leer un archivo real de `tests/fixtures/` y volverlo a escribir conserva idénticas las coordenadas relativas, cambios de color, saltos y recortes.
- [ ] **División de pasos largos:** Todo desplazamiento que supere `12.1 mm` (`.DST`) o `12.7 mm` (`.EXP`) se subdivide automáticamente en saltos intermedios válidos sin pérdida de precisión acumulada.

## 3. Validación de Motores de Puntada (`core-geom`)
- [ ] **Filtro físico:** Ninguna puntada normal generada mide menos de `0.30 mm` (o el mínimo configurado).
- [ ] **Satén (`Plumetís`):**
  - [ ] Interpola correctamente la tabla de *Auto Spacing* según el ancho instantáneo.
  - [ ] Divide puntadas `> 7.00 mm` mediante *Auto Split* sin formar surcos lineales.
  - [ ] Aplica *Shortening* o *Smart Corners* (`Mitra` / `Gorra`) en ángulos agudos sin acumular penetraciones en el radio interior.
- [ ] **Tatami:**
  - [ ] Soporta polígonos cóncavos y polígonos con múltiples agujeros internos (*holes*).
  - [ ] Respeta el desplazamiento alterno (*stagger* A/B) y el traslape (*overlap* de filas) entre sub-segmentos.
- [ ] **Refuerzo (`Underlay`) y Compensación:**
  - [ ] El *Underlay* se dibuja antes que la capa de cobertura y respeta el margen interno para no asomar por los bordes.
  - [ ] La *Pull Compensation* expande el polígono perpendicularmente al ángulo de puntada.

## 4. Validación del Copiloto IA (`smart-assist`)
- [ ] El modelo arranca funcional desde el primer uso con reglas físicas base (*priors*) sin requerir datos previos.
- [ ] Los ajustes manuales del usuario se persisten en SQLite local al guardar el proyecto y actualizan las predicciones futuras sin bloquear la UI.