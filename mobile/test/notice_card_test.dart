import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:conduit_mobile/core/models/notice.dart';
import 'package:conduit_mobile/ui/screens/notices_screen.dart';

Notice _notice(String kind, {String app = 'radarr', String? link, bool canReplace = false}) => Notice(
      id: 1,
      kind: kind,
      status: 'open',
      title: 'Paws.2024.1080p.WEB.mkv',
      message: 'Radarr doesn\'t recognise this.',
      app: app,
      instance: 'Radarr',
      link: link,
      canReplace: canReplace,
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

  testWidgets('a worse copy can replace the library\'s, after showing both', (tester) async {
    await _show(tester, _notice('import', canReplace: true));
    expect(find.text('Replace the library\'s copy…'), findsOneWidget);
    expect(find.text('Keep what I have'), findsOneWidget);
    expect(find.text('Try importing again'), findsNothing, reason: 'it would be refused again');

    await _show(tester, _notice('import', canReplace: true), canFix: false);
    expect(find.text('Replace the library\'s copy…'), findsNothing, reason: 'only admins can replace files');

    final preview = ReplacePreview.fromJson({
      'instance': 'Radarr',
      'title': 'Paws',
      'files': [
        {'old_quality': 'Remux-1080p', 'old_size': 3500000000, 'new_name': 'Paws.mkv', 'new_quality': 'Bluray-1080p', 'new_size': 1600000000},
      ],
      'recycle_bin': false,
      'may_upgrade_again': true,
    });
    await tester.pumpWidget(MaterialApp(home: ReplaceDialog(preview: preview)));
    expect(find.text('Remux-1080p • 3.5 GB'), findsOneWidget);
    expect(find.text('Bluray-1080p • 1.6 GB'), findsOneWidget);
    expect(find.textContaining('for good'), findsOneWidget);
    expect(find.textContaining('replace it again'), findsOneWidget);
  });
}
