import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:conduit_mobile/core/models/cluster_stats.dart';
import 'package:conduit_mobile/core/utils/chart_window.dart';
import 'package:conduit_mobile/ui/widgets/bandwidth_chart.dart';

final _t0 = DateTime(2026, 1, 1, 12);
BandwidthPoint _p(int minute, int down, [int up = 1024]) =>
    BandwidthPoint(timestamp: _t0.add(Duration(minutes: minute)), downloadSpeed: down, uploadSpeed: up);

void main() {
  test('zooming keeps the moment under the fingers and stays inside the range', () {
    const full = ChartWindow(0, 1000);
    final z = full.zoomed(full: full, scale: 4, fromFraction: 0.5, toFraction: 0.5, minSpan: 100)!;
    expect((z.start, z.end), (375, 625));
    // Dragging right shows earlier times, but never before the start.
    final moved = z.zoomed(full: full, scale: 1, fromFraction: 0, toFraction: 1, minSpan: 100)!;
    expect((moved.start, moved.end), (125, 375));
    final edge = moved.zoomed(full: full, scale: 1, fromFraction: 0, toFraction: 1, minSpan: 100)!;
    expect((edge.start, edge.end), (0, 250));
    expect(full.zoomed(full: full, scale: 999, fromFraction: 0.5, toFraction: 0.5, minSpan: 100)!.span, 100);
    expect(z.zoomed(full: full, scale: 0.1, fromFraction: 0.5, toFraction: 0.5, minSpan: 100), isNull);
  });

  test('thinning a long range keeps its spikes', () {
    final points = [for (var i = 0; i < 4000; i++) _p(i, i == 1234 ? 9000 : 10)];
    final few = thinned(points, 300);
    expect(few.length, lessThanOrEqualTo(300));
    expect(few.map((p) => p.downloadSpeed), contains(9000));
  });

  test('a window takes one reading either side, and copes with a gap', () {
    final points = [_p(0, 1), _p(1, 2), _p(2, 3), _p(60, 4)];
    ChartWindow w(int a, int b) => ChartWindow(timeOf(_p(a, 0)), timeOf(_p(b, 0)));
    expect(pointsIn(points, w(1, 1)).map((p) => p.downloadSpeed), [1, 2, 3]);
    expect(pointsIn(points, w(20, 30)).map((p) => p.downloadSpeed), [3, 4]);
    expect(pointsIn(points, w(70, 80)).map((p) => p.downloadSpeed), [4]);
  });

  Future<Rect> show(WidgetTester t) async {
    await t.pumpWidget(MaterialApp(
      home: Scaffold(
        body: ListView(children: [
          BandwidthChart(points: [for (var i = 0; i <= 120; i++) _p(i, 1024 * i)], downloadNow: 7 * 1024, uploadNow: 1024),
          const SizedBox(height: 2000),
        ]),
      ),
    ));
    return t.getRect(find.byType(BandwidthChart));
  }

  testWidgets('dragging reads a moment, and letting go returns to now', (t) async {
    final r = await show(t);
    expect(find.text('7.0 KB/s'), findsOneWidget);
    final g = await t.startGesture(Offset(r.left + 20, r.bottom - 60));
    await g.moveBy(const Offset(60, 0));
    await g.moveBy(Offset((r.width - BandwidthChart.axisWidth) / 2 - 80, 0));
    await t.pump();
    expect(find.text('60.0 KB/s'), findsOneWidget);
    expect(find.textContaining('13:00'), findsWidgets);
    await g.up();
    await t.pump();
    expect(find.text('7.0 KB/s'), findsOneWidget);
  });

  testWidgets('pinching zooms and the button puts it back', (t) async {
    final r = await show(t);
    final y = r.bottom - 60;
    final a = await t.startGesture(Offset(300, y), pointer: 1);
    final b = await t.startGesture(Offset(340, y), pointer: 2);
    for (var i = 0; i < 8; i++) {
      await a.moveBy(const Offset(-8, 0));
      await b.moveBy(const Offset(8, 0));
    }
    await a.up();
    await b.up();
    await t.pump();
    await t.tap(find.text('Reset zoom'));
    await t.pump();
    expect(find.text('Reset zoom'), findsNothing);
  });

  testWidgets('the page still scrolls when the drag starts on the graph', (t) async {
    final r = await show(t);
    await t.dragFrom(Offset(300, r.bottom - 60), const Offset(0, -150));
    await t.pump();
    expect(t.getTopLeft(find.byType(BandwidthChart)).dy, lessThan(r.top - 50));
  });

  testWidgets('tapping a tile hides its line, but never both', (t) async {
    await show(t);
    await t.tap(find.text('Download'));
    await t.pump();
    expect(find.byIcon(Icons.visibility_off_outlined), findsOneWidget);
    await t.tap(find.text('Upload'));
    await t.pump();
    expect(find.byIcon(Icons.visibility_off_outlined), findsOneWidget);
    expect(find.byIcon(Icons.arrow_downward), findsOneWidget);
  });
}
