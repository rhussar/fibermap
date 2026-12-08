"""Run with PyQGIS. Set FIBERMAP_BENCH to the absolute path of the test KMZ."""

import os
from pathlib import Path
from statistics import median
from time import perf_counter

from qgis.core import (
    Qgis,
    QgsApplication,
    QgsCoordinateReferenceSystem,
    QgsMapRendererParallelJob,
    QgsMapSettings,
    QgsProviderRegistry,
    QgsRectangle,
    QgsVectorLayer,
)
from qgis.PyQt.QtCore import QSize

app = QgsApplication.instance()
if app is None:
    app = QgsApplication([], False)
    app.initQgis()


def open_and_render(path):
    start = perf_counter()
    sublayers = QgsProviderRegistry.instance().querySublayers(str(path))
    layers = [QgsVectorLayer(entry.uri(), entry.name(), entry.providerKey()) for entry in sublayers]
    if not layers or not all(layer.isValid() for layer in layers):
        raise RuntimeError(f"Could not open all layers in {path}")

    settings = QgsMapSettings()
    settings.setLayers(layers)
    settings.setDestinationCrs(QgsCoordinateReferenceSystem("EPSG:3857"))
    settings.setOutputSize(QSize(2880, 1800))
    settings.setOutputDpi(192)
    settings.setFlag(Qgis.MapSettingsFlag.Antialiasing)

    bounds = QgsRectangle()
    for layer in layers:
        bounds.combineExtentWith(settings.layerExtentToOutputExtent(layer, layer.extent()))
    units_per_pixel = max(bounds.width() / 2720, bounds.height() / 1640)
    center = bounds.center()
    bounds = QgsRectangle.fromCenterAndSize(center, 2880 * units_per_pixel, 1800 * units_per_pixel)
    settings.setExtent(bounds)

    job = QgsMapRendererParallelJob(settings)
    job.start()
    job.waitForFinished()
    elapsed = perf_counter() - start
    if job.errors() or job.renderedImage().isNull():
        raise RuntimeError("QGIS could not render the benchmark image")
    return elapsed, sum(layer.featureCount() for layer in layers)


path = Path(os.environ["FIBERMAP_BENCH"]).resolve(strict=True)
trials = [open_and_render(path) for _ in range(4)]
lines = [f"QGIS {Qgis.QGIS_VERSION}"]
for index, (elapsed, count) in enumerate(trials, start=1):
    lines.append(f"Trial {index}: {elapsed:.3f} s ({count} features)")
lines.append(f"Median: {median(elapsed for elapsed, _ in trials[1:]):.3f} s")
report = "\n".join(lines) + "\n"
print(report, flush=True)
if output := os.environ.get("FIBERMAP_QGIS_REPORT"):
    Path(output).write_text(report, encoding="utf-8")
