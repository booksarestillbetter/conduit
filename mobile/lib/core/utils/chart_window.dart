import 'dart:math';
import '../models/cluster_stats.dart';

/// The stretch of time a chart shows, in milliseconds since the epoch.
class ChartWindow {
  final double start;
  final double end;
  const ChartWindow(this.start, this.end);

  double get span => end - start;

  /// This window pinched by [scale] (2 = twice as close), with the moment that was under the
  /// fingers at [fromFraction] of the width now at [toFraction]. Stays inside [full] and never
  /// shows less than [minSpan]. Null when that is all of [full].
  ChartWindow? zoomed({
    required ChartWindow full,
    required double scale,
    required double fromFraction,
    required double toFraction,
    required double minSpan,
  }) {
    final wanted = max(span / max(scale, 0.01), min(minSpan, full.span));
    if (wanted >= full.span * 0.999) return null;
    final held = start + span * fromFraction;
    final from = (held - wanted * toFraction).clamp(full.start, full.end - wanted);
    return ChartWindow(from, from + wanted);
  }
}

double timeOf(BandwidthPoint p) => p.timestamp.millisecondsSinceEpoch.toDouble();

/// The readings inside [w], plus one either side so the lines reach the edges.
List<BandwidthPoint> pointsIn(List<BandwidthPoint> points, ChartWindow w) {
  final first = points.indexWhere((p) => timeOf(p) >= w.start);
  if (first < 0) return points.isEmpty ? const [] : [points.last];
  var last = points.lastIndexWhere((p) => timeOf(p) <= w.end);
  if (last < first - 1) last = first - 1;
  return points.sublist(max(0, first - 1), min(points.length, last + 2));
}

/// At most about [limit] readings, keeping the busiest of each group so a spike never disappears.
List<BandwidthPoint> thinned(List<BandwidthPoint> points, int limit) {
  if (points.length <= limit) return points;
  final size = (points.length / limit).ceil();
  return [
    for (var i = 0; i < points.length; i += size)
      points.sublist(i, min(i + size, points.length)).reduce((a, b) => BandwidthPoint(
            timestamp: a.timestamp,
            downloadSpeed: max(a.downloadSpeed, b.downloadSpeed),
            uploadSpeed: max(a.uploadSpeed, b.uploadSpeed),
          )),
  ];
}

/// The reading closest to [time].
BandwidthPoint? nearest(List<BandwidthPoint> points, double time) {
  BandwidthPoint? best;
  for (final p in points) {
    if (best == null || (timeOf(p) - time).abs() < (timeOf(best) - time).abs()) best = p;
  }
  return best;
}
