import 'dart:math';
import 'package:flutter/gestures.dart';
import 'package:material_ui/material_ui.dart';
import 'package:fl_chart/fl_chart.dart';
import 'package:intl/intl.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/cluster_stats.dart';
import '../../core/utils/chart_window.dart';
import '../../core/utils/formatters.dart';

/// Download and upload over time. Drag or tap to read a moment, pinch to zoom in on time, drag
/// with two fingers to move along it, and tap a tile to hide or show its line.
class BandwidthChart extends StatefulWidget {
  final List<BandwidthPoint> points;
  final double height;

  /// Speeds right now, shown while no moment is picked.
  final int downloadNow;
  final int uploadNow;

  /// Always show this much time up to the last reading, even before there are readings for it.
  final Duration? span;

  /// The closest it zooms in.
  final Duration minSpan;

  /// Room for the speeds down the right side.
  static const double axisWidth = 68;

  const BandwidthChart({
    super.key,
    required this.points,
    this.height = 160,
    this.downloadNow = 0,
    this.uploadNow = 0,
    this.span,
    this.minSpan = const Duration(minutes: 5),
  });

  @override
  State<BandwidthChart> createState() => _BandwidthChartState();
}

class _BandwidthChartState extends State<BandwidthChart> {
  ChartWindow? _zoom;
  double? _cursor;
  bool _showDown = true;
  bool _showUp = true;

  ChartWindow? _pinchFrom;
  double _pinchFraction = 0;

  static ChartWindow _fullOf(BandwidthChart w) {
    final end = timeOf(w.points.last);
    final first = timeOf(w.points.first);
    final start = w.span == null ? first : end - w.span!.inMilliseconds;
    return ChartWindow(min(start, end - 60000), end);
  }

  @override
  void didUpdateWidget(BandwidthChart old) {
    super.didUpdateWidget(old);
    final zoom = _zoom;
    if (zoom == null || _pinchFrom != null || widget.points.isEmpty || old.points.isEmpty) return;
    // Zoomed in on the latest readings: keep up with them. Anywhere else: stay put.
    final before = _fullOf(old).end, now = _fullOf(widget).end;
    if ((zoom.end - before).abs() < 1) _zoom = ChartWindow(zoom.start + now - before, now);
  }

  void _toggle({required bool download}) => setState(() {
        if (download) {
          _showDown = !_showDown;
          if (!_showDown) _showUp = true;
        } else {
          _showUp = !_showUp;
          if (!_showUp) _showDown = true;
        }
      });

  @override
  Widget build(BuildContext context) {
    if (widget.points.isEmpty) {
      return SizedBox(
        height: widget.height,
        child: const Center(
          child: Text('No bandwidth readings yet', style: TextStyle(color: ConduitColors.textMuted, fontSize: 12)),
        ),
      );
    }
    final full = _fullOf(widget);
    final window = _zoom ?? full;
    final visible = pointsIn(widget.points, window);
    final picked = _cursor == null ? null : nearest(visible, _cursor!);
    final longRange = window.span > const Duration(hours: 24).inMilliseconds;
    final withSeconds = window.span < const Duration(minutes: 10).inMilliseconds;
    final axisFormat = longRange ? DateFormat('EEE HH:mm') : DateFormat(withSeconds ? 'HH:mm:ss' : 'HH:mm');
    DateTime at(double ms) => DateTime.fromMillisecondsSinceEpoch(ms.round());

    return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
      Row(children: [
        Expanded(
          child: _SeriesTile(
            label: 'Download',
            icon: Icons.arrow_downward,
            color: ConduitColors.download,
            speed: picked?.downloadSpeed ?? widget.downloadNow,
            readings: [for (final p in visible) p.downloadSpeed],
            shown: _showDown,
            onTap: () => _toggle(download: true),
          ),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: _SeriesTile(
            label: 'Upload',
            icon: Icons.arrow_upward,
            color: ConduitColors.upload,
            speed: picked?.uploadSpeed ?? widget.uploadNow,
            readings: [for (final p in visible) p.uploadSpeed],
            shown: _showUp,
            onTap: () => _toggle(download: false),
          ),
        ),
      ]),
      SizedBox(
        height: 32,
        child: Row(children: [
          Expanded(
            child: Text(
              picked != null
                  ? DateFormat(withSeconds ? 'EEE d MMM, HH:mm:ss' : 'EEE d MMM, HH:mm').format(picked.timestamp)
                  : _zoom == null
                      ? 'Drag to read a moment, pinch to zoom'
                      : '${axisFormat.format(at(window.start))} to ${axisFormat.format(at(window.end))}',
              overflow: TextOverflow.ellipsis,
              style: TextStyle(color: picked == null ? ConduitColors.textMuted : ConduitColors.textPrimary, fontSize: 11),
            ),
          ),
          if (_zoom != null)
            TextButton.icon(
              onPressed: () => setState(() => _zoom = null),
              icon: const Icon(Icons.zoom_out_map, size: 14),
              label: const Text('Reset zoom', style: TextStyle(fontSize: 11)),
              style: TextButton.styleFrom(visualDensity: VisualDensity.compact, foregroundColor: ConduitColors.brandLight),
            ),
        ]),
      ),
      SizedBox(
        height: widget.height,
        child: LayoutBuilder(
          builder: (context, box) => _gestures(
            plotWidth: max(1, box.maxWidth - BandwidthChart.axisWidth),
            full: full,
            window: window,
            child: _chart(window, thinned(visible, 360), picked, axisFormat, at),
          ),
        ),
      ),
      if (picked != null && picked.topTorrents.isNotEmpty) _TopTorrents(picked.topTorrents.take(3).toList()),
    ]);
  }

  Widget _gestures({
    required double plotWidth,
    required ChartWindow full,
    required ChartWindow window,
    required Widget child,
  }) {
    double fraction(double dx) => (dx / plotWidth).clamp(0.0, 1.0);
    double timeAt(double dx) => window.start + window.span * fraction(dx);

    return MouseRegion(
      onHover: (e) => setState(() => _cursor = timeAt(e.localPosition.dx)),
      onExit: (_) => setState(() => _cursor = null),
      child: RawGestureDetector(
        behavior: HitTestBehavior.opaque,
        gestures: {
          TapGestureRecognizer: GestureRecognizerFactoryWithHandlers<TapGestureRecognizer>(
            TapGestureRecognizer.new,
            (r) => r.onTapUp = (d) {
              if (d.kind == PointerDeviceKind.mouse) return; // hovering already shows it
              setState(() => _cursor = _cursor == null ? timeAt(d.localPosition.dx) : null);
            },
          ),
          _ChartGesture: GestureRecognizerFactoryWithHandlers<_ChartGesture>(
            _ChartGesture.new,
            (r) => r
              ..onStart = (d) {
                if (d.pointerCount < 2) {
                  setState(() => _cursor = timeAt(d.localFocalPoint.dx));
                } else {
                  _pinchFrom = window;
                  _pinchFraction = fraction(d.localFocalPoint.dx);
                  setState(() => _cursor = null);
                }
              }
              ..onUpdate = (d) {
                final from = _pinchFrom;
                if (from == null) {
                  setState(() => _cursor = timeAt(d.localFocalPoint.dx));
                  return;
                }
                setState(() => _zoom = from.zoomed(
                      full: full,
                      scale: d.scale,
                      fromFraction: _pinchFraction,
                      toFraction: fraction(d.localFocalPoint.dx),
                      minSpan: widget.minSpan.inMilliseconds.toDouble(),
                    ));
              }
              ..onEnd = (_) {
                _pinchFrom = null;
                setState(() => _cursor = null);
              },
          ),
        },
        child: child,
      ),
    );
  }

  Widget _chart(
    ChartWindow window,
    List<BandwidthPoint> points,
    BandwidthPoint? picked,
    DateFormat axisFormat,
    DateTime Function(double) at,
  ) {
    // Minutes since the window's start: small numbers keep the drawing precise.
    double x(double ms) => (ms - window.start) / 60000;
    final maxX = window.span / 60000;
    var top = 64.0 * 1024;
    for (final p in points) {
      if (_showDown) top = max(top, p.downloadSpeed.toDouble());
      if (_showUp) top = max(top, p.uploadSpeed.toDouble());
    }
    final maxY = top * 1.15;

    LineChartBarData line(int Function(BandwidthPoint) speed, Color color) => LineChartBarData(
          spots: [for (final p in points) FlSpot(x(timeOf(p)), speed(p).toDouble())],
          isCurved: true,
          curveSmoothness: 0.2,
          preventCurveOverShooting: true,
          color: color,
          barWidth: 2,
          isStrokeCapRound: true,
          dotData: FlDotData(show: points.length == 1),
          belowBarData: BarAreaData(
            show: true,
            gradient: LinearGradient(
              begin: Alignment.topCenter,
              end: Alignment.bottomCenter,
              colors: [color.withValues(alpha: 0.32), color.withValues(alpha: 0)],
            ),
          ),
        );

    // The picked reading's dots, as their own series: the lines may be thinned past it.
    LineChartBarData dot(int speed, Color color) => LineChartBarData(
          spots: [FlSpot(x(timeOf(picked!)), speed.toDouble())],
          color: color,
          dotData: FlDotData(
            getDotPainter: (_, _, _, _) =>
                FlDotCirclePainter(radius: 4, color: color, strokeWidth: 2, strokeColor: ConduitColors.surface),
          ),
        );

    Widget axisText(String text) =>
        Text(text, maxLines: 1, softWrap: false, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 9, fontFamily: 'monospace'));

    return LineChart(
      duration: Duration.zero,
      LineChartData(
        minX: 0,
        maxX: maxX,
        minY: 0,
        maxY: maxY,
        clipData: const FlClipData.all(),
        lineTouchData: const LineTouchData(enabled: false),
        borderData: FlBorderData(show: false),
        gridData: FlGridData(
          drawVerticalLine: false,
          horizontalInterval: maxY / 3,
          getDrawingHorizontalLine: (_) => const FlLine(color: ConduitColors.borderSubtle, strokeWidth: 1),
        ),
        extraLinesData: ExtraLinesData(verticalLines: [
          if (picked != null) VerticalLine(x: x(timeOf(picked)), color: ConduitColors.textSecondary, strokeWidth: 1),
        ]),
        titlesData: FlTitlesData(
          leftTitles: const AxisTitles(),
          topTitles: const AxisTitles(),
          rightTitles: AxisTitles(
            sideTitles: SideTitles(
              showTitles: true,
              reservedSize: BandwidthChart.axisWidth,
              interval: maxY / 3,
              getTitlesWidget: (value, _) => Padding(
                padding: const EdgeInsets.only(left: 6),
                child: axisText(Formatters.formatSpeed(value.toInt())),
              ),
            ),
          ),
          bottomTitles: AxisTitles(
            sideTitles: SideTitles(
              showTitles: true,
              reservedSize: 20,
              interval: maxX / 4,
              getTitlesWidget: (value, meta) {
                // The ends would hang over the edges.
                if (value <= maxX * 0.05 || value >= maxX * 0.95) return const SizedBox.shrink();
                return Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: axisText(axisFormat.format(at(window.start + value * 60000))),
                );
              },
            ),
          ),
        ),
        lineBarsData: [
          if (_showDown) line((p) => p.downloadSpeed, ConduitColors.downloadLine),
          if (_showUp) line((p) => p.uploadSpeed, ConduitColors.uploadLine),
          if (_showDown && picked != null) dot(picked.downloadSpeed, ConduitColors.downloadLine),
          if (_showUp && picked != null) dot(picked.uploadSpeed, ConduitColors.uploadLine),
        ],
      ),
    );
  }
}

/// One finger reads the chart, two zoom it. Two fingers take the touch straight away, or the
/// page would scroll under a pinch.
class _ChartGesture extends ScaleGestureRecognizer {
  @override
  void handleEvent(PointerEvent event) {
    super.handleEvent(event);
    if (event is PointerMoveEvent && pointerCount >= 2) resolve(GestureDisposition.accepted);
  }
}

/// A line's name, color and speed; tapping hides or shows the line.
class _SeriesTile extends StatelessWidget {
  final String label;
  final IconData icon;
  final Color color;
  final int speed;
  final List<int> readings;
  final bool shown;
  final VoidCallback onTap;
  const _SeriesTile({
    required this.label,
    required this.icon,
    required this.color,
    required this.speed,
    required this.readings,
    required this.shown,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    final peak = readings.fold(0, max);
    final average = readings.isEmpty ? 0 : readings.fold(0, (a, b) => a + b) ~/ readings.length;
    return Semantics(
      button: true,
      toggled: shown,
      child: Opacity(
        opacity: shown ? 1 : 0.45,
        child: Material(
          color: color.withValues(alpha: 0.08),
          borderRadius: BorderRadius.circular(10),
          child: InkWell(
            borderRadius: BorderRadius.circular(10),
            onTap: onTap,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: color.withValues(alpha: 0.3)),
              ),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Row(children: [
                  Icon(shown ? icon : Icons.visibility_off_outlined, size: 13, color: color),
                  const SizedBox(width: 4),
                  Text(label, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 11)),
                ]),
                const SizedBox(height: 2),
                FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(Formatters.formatSpeed(speed),
                      style: TextStyle(color: color, fontSize: 18, fontWeight: FontWeight.w800, fontFamily: 'monospace')),
                ),
                const SizedBox(height: 2),
                Text('peak ${Formatters.formatSpeed(peak)}\navg ${Formatters.formatSpeed(average)}',
                    style: const TextStyle(color: ConduitColors.textMuted, fontSize: 10, height: 1.3)),
              ]),
            ),
          ),
        ),
      ),
    );
  }
}

/// What was moving the most data at the picked moment.
class _TopTorrents extends StatelessWidget {
  final List<TorrentBandwidthContributor> torrents;
  const _TopTorrents(this.torrents);

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.only(top: 8),
        child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
          const Text('Busiest torrents then', style: TextStyle(color: ConduitColors.textMuted, fontSize: 10)),
          for (final t in torrents)
            Padding(
              padding: const EdgeInsets.only(top: 3),
              child: Row(children: [
                Expanded(child: Text(t.name, maxLines: 1, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 11))),
                const SizedBox(width: 8),
                if (t.downloadSpeed > 0)
                  Text('↓${Formatters.formatSpeed(t.downloadSpeed)}',
                      style: const TextStyle(color: ConduitColors.download, fontSize: 10, fontFamily: 'monospace')),
                if (t.uploadSpeed > 0)
                  Text(' ↑${Formatters.formatSpeed(t.uploadSpeed)}',
                      style: const TextStyle(color: ConduitColors.upload, fontSize: 10, fontFamily: 'monospace')),
              ]),
            ),
        ]),
      );
}
