# Skill: Aprendizaje Continuo Local (`smart-assist`)

1. **Extracción de Features (`metrics.rs`):**
   - Por cada objeto digitalizado, calcular: `object_kind`, `area_mm2`, `perimeter_mm`, `min_width_mm`, `avg_width_mm`, `max_width_mm`, `max_curvature`, `hole_count` y `fabric_profile_id`.
2. **Inferencia con Fallback Seguro (`predictor.rs`):**
   - Si el historial en SQLite tiene `< 10` muestras para ese tipo de objeto/tela, devolver los valores de las reglas físicas base (*priors*).
   - Con $\ge 10$ muestras, combinar la predicción del modelo tabular local con los *priors* y acotar la salida dentro de los límites físicos seguros de `GUARDRAILS.md`.
3. **Captura de Feedback (`trainer.rs`):**
   - Al ejecutar `Guardar diseño`, comparar los parámetros sugeridos inicialmente vs. los parámetros finales confirmados por el usuario.
   - Registrar en SQLite solo los objetos modificados o confirmados en diseños guardados (nunca en borradores descartados) y actualizar pesos en segundo plano.