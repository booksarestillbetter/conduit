import 'dart:math';
import 'package:material_ui/material_ui.dart';
import 'package:fl_chart/fl_chart.dart';
import 'package:intl/intl.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/cluster_stats.dart';
import '../../core/utils/formatters.dart';

class BandwidthChart extends StatelessWidget {
  final List<BandwidthPoint> points;
  final double height;

  const BandwidthChart({
    super.key,
    required this.points,
    this.height = 140,
  });

  @override
  Widget build(BuildContext context) {
    if (points.isEmpty) {
      return Container(
        height: height,
        alignment: Alignment.center,
        child: const Text(
          'No bandwidth readings yet',
          style: TextStyle(color: ConduitColors.textMuted, fontSize: 12),
        ),
      );
    }

    final dlSpots = <FlSpot>[];
    final ulSpots = <FlSpot>[];

    // X is minutes since the first reading, so server history (one point a minute) and live
    // readings (every few seconds) sit at their real times.
    final start = points.first.timestamp;
    double xOf(DateTime t) => t.difference(start).inMilliseconds / 60000.0;
    var maxSpeed = 1024.0 * 1024.0; // Min 1 MB/s ceiling
    for (final p in points) {
      final x = xOf(p.timestamp);
      dlSpots.add(FlSpot(x, p.downloadSpeed.toDouble()));
      ulSpots.add(FlSpot(x, p.uploadSpeed.toDouble()));
      maxSpeed = max(maxSpeed, max(p.downloadSpeed.toDouble(), p.uploadSpeed.toDouble()));
    }
    final maxX = max(xOf(points.last.timestamp), 1.0);
    final spanMinutes = maxX;
    final timeFormat = spanMinutes > 24 * 60 ? DateFormat('EEE HH:mm') : DateFormat('HH:mm');

    // Add 15% headroom
    final maxY = maxSpeed * 1.15;

    return SizedBox(
      height: height,
      child: LineChart(
        LineChartData(
          minX: 0,
          maxX: maxX,
          minY: 0,
          maxY: maxY,
          gridData: FlGridData(
            show: true,
            drawVerticalLine: false,
            horizontalInterval: maxY / 3,
            getDrawingHorizontalLine: (value) => const FlLine(
              color: ConduitColors.borderSubtle,
              strokeWidth: 1,
              dashArray: [4, 4],
            ),
          ),
          titlesData: FlTitlesData(
            leftTitles: const AxisTitles(sideTitles: SideTitles(showTitles: false)),
            topTitles: const AxisTitles(sideTitles: SideTitles(showTitles: false)),
            rightTitles: AxisTitles(
              sideTitles: SideTitles(
                showTitles: true,
                reservedSize: 45,
                interval: maxY / 3,
                getTitlesWidget: (value, meta) {
                  return Padding(
                    padding: const EdgeInsets.only(left: 4),
                    child: Text(
                      Formatters.formatBytes(value.toInt()),
                      style: const TextStyle(
                        color: ConduitColors.textMuted,
                        fontSize: 9,
                        fontFamily: 'monospace',
                      ),
                    ),
                  );
                },
              ),
            ),
            bottomTitles: AxisTitles(
              sideTitles: SideTitles(
                showTitles: true,
                reservedSize: 18,
                interval: maxX / 3,
                getTitlesWidget: (value, meta) {
                  if (value == meta.max && value != 0) return const SizedBox.shrink();
                  final t = start.add(Duration(milliseconds: (value * 60000).round()));
                  return Text(
                    timeFormat.format(t),
                    style: const TextStyle(color: ConduitColors.textMuted, fontSize: 9, fontFamily: 'monospace'),
                  );
                },
              ),
            ),
          ),
          borderData: FlBorderData(show: false),
          lineTouchData: LineTouchData(
            touchTooltipData: LineTouchTooltipData(
              getTooltipItems: (touchedSpots) {
                if (touchedSpots.isEmpty) return [];
                final when = start.add(Duration(milliseconds: (touchedSpots.first.x * 60000).round()));

                return touchedSpots.map((spot) {
                  final isDl = spot.barIndex == 0;
                  var text = '${isDl ? "↓ " : "↑ "}${Formatters.formatSpeed(spot.y.toInt())}';
                  if (isDl) text = '${timeFormat.format(when)}\n$text';

                  return LineTooltipItem(
                    text,
                    TextStyle(
                      color: isDl ? ConduitColors.brandLight : ConduitColors.successLight,
                      fontWeight: FontWeight.bold,
                      fontSize: 11,
                    ),
                  );
                }).toList();
              },
            ),
          ),
          lineBarsData: [
            // Download Speed Series (Sky Blue)
            LineChartBarData(
              spots: dlSpots,
              isCurved: true,
              curveSmoothness: 0.2,
              color: ConduitColors.brandLight,
              barWidth: 2,
              isStrokeCapRound: true,
              dotData: const FlDotData(show: false),
              belowBarData: BarAreaData(
                show: true,
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [
                    ConduitColors.brand.withValues(alpha: 0.3),
                    ConduitColors.brand.withValues(alpha: 0.0),
                  ],
                ),
              ),
            ),
            // Upload Speed Series (Emerald Green)
            LineChartBarData(
              spots: ulSpots,
              isCurved: true,
              curveSmoothness: 0.2,
              color: ConduitColors.successLight,
              barWidth: 2,
              isStrokeCapRound: true,
              dotData: const FlDotData(show: false),
              belowBarData: BarAreaData(
                show: true,
                gradient: LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [
                    ConduitColors.success.withValues(alpha: 0.25),
                    ConduitColors.success.withValues(alpha: 0.0),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
