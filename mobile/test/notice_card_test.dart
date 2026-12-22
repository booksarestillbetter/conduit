import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:conduit_mobile/core/models/notice.dart';
import 'package:conduit_mobile/ui/screens/notices_screen.dart';

Notice _notice(String kind, {String app = 'radarr', String? link}) => Notice(
      id: 1,
      kind: kind,
      status: 'open',
      title: 'Paws.2024.1080p.WEB.mkv',
      message: 'Radarr doesn\'t recognise this.',
      app: app,
      instance: 'Radarr',
      link: link,
      openedAt: DateTime.now().subtract(const Duration(minutes: 5)),
    );

Future<void> _show(WidgetTester tester, Notice n, {bool canFix = true}) => tester.pumpWidget(MaterialApp(
      home: Scaffold(body: NoticeCard(notice: n, canFix: canFix, onChanged: () async {})),
    ));

void main() {
  testWidgets('each kind of notice offers what can be done about it', (tester) async {
    await _show(tester, _notice('match'));
    expect(find.text('Pick what it is'), findsOneWidget);
    expect(find.text('Dismiss'), findsOneWidget);
    expect(find.text('Radarr • 5 min ago'), findsOneWidget);

    await _show(tester, _notice('file'));
    expect(find.text('Import as…'), findsOneWidget);

    await _show(tester, _notice('import'));
    expect(find.text('Try importing again'), findsOneWidget);
    expect(find.text('Pick what it is'), findsOneWidget);

    await _show(tester, _notice('queue', link: 'https://radarr.example.com/activity/queue'));
    expect(find.text('Open its queue'), findsOneWidget);
    expect(find.text('Pick what it is'), findsNothing);

    await _show(tester, _notice('match', app: 'lidarr'));
    expect(find.text('Pick what it is'), findsNothing, reason: 'music is matched in Lidarr');

    await _show(tester, _notice('match'), canFix: false);
    expect(find.text('Pick what it is'), findsNothing, reason: 'only admins can say what a download is');
    expect(find.text('Dismiss'), findsOneWidget);
  });
}
