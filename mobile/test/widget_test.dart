import 'package:material_ui/material_ui.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:conduit_mobile/main.dart';
import 'package:shared_preferences/shared_preferences.dart';

void main() {
  setUp(() {
    SharedPreferences.setMockInitialValues({});
  });

  testWidgets('Conduit Mobile starts', (WidgetTester tester) async {
    await tester.pumpWidget(const ConduitApp());
    // The first screen shows a spinner while it checks for a saved session, so it never
    // "settles"; pump a fixed time instead of pumpAndSettle.
    await tester.pump(const Duration(seconds: 1));
    expect(find.byType(MaterialApp), findsOneWidget);
  });
}
