# FTD-05: Diseño Técnico del Copiloto Adaptativo (`smart-assist`)

## 1. Esquema de Persistencia Local (SQLite)
- `fabric_profiles`: `(id, name, base_pull_comp, base_density_mult, default_underlay)`
- `digitizing_events`: `(id, timestamp, fabric_id, object_kind, area, perimeter, min_w, avg_w, max_w, max_curv, hole_count, suggested_json, final_json, accepted_unchanged)`
- `model_weights`: `(context_key, weights_blob, sample_count, updated_at)`

## 2. Pipeline de Inferencia y Aprendizaje
1. **Extracción:** Al cerrar un objeto en el lienzo, `core-geom::metrics` calcula el vector numérico de características geométricas en $< 1\text{ ms}$.
2. **Predicción:** `smart-assist` consulta los pesos locales para el par `(fabric_id, object_kind)` y emite una sugerencia de parámetros (*Ghost Preview*).
3. **Actualización Incremental:** Al guardar el diseño (`Ctrl+S`), se registra la diferencia entre lo sugerido y lo confirmado por el usuario, ajustando los regresores locales (Ridge / Gradient Boosted Trees ligeros) en un hilo secundario.