import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:conduit_mobile/core/models/torrent.dart';
import 'package:conduit_mobile/ui/widgets/torrent_error_banner.dart';

void main() {
  var asked = 0;
  Future<void> show(WidgetTester tester, String error) => tester.pumpWidget(MaterialApp(
        home: Scaffold(
          body: TorrentErrorBanner(
            torrent: Torrent.fromJson({'compound_id': 'box:1', 'name': 'Paws', 'status': error.isEmpty ? 'seeding' : 'error', 'error_string': error}),
            onVerify: () async {
              asked++;
              return true;
            },
          ),
        ),
      ));

  testWidgets('shows the error, and offers to repair damaged data only', (tester) async {
    await show(tester, '');
    expect(find.byIcon(Icons.error_outline), findsNothing);

    await show(tester, 'Unregistered torrent');
    expect(find.text('Unregistered torrent'), findsOneWidget);
    expect(find.text('Verify'), findsNothing);

    await show(tester, 'Please Verify Local Data! Piece #12 is corrupt.');
    await tester.tap(find.text('Verify'));
    await tester.pump();
    expect(asked, 1);
    expect(find.textContaining('Checking the data'), findsOneWidget);
  });
}
