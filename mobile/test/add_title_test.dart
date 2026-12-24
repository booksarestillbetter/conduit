import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:conduit_mobile/core/models/notice.dart';
import 'package:conduit_mobile/core/models/search_result.dart';
import 'package:conduit_mobile/ui/widgets/add_title_sheet.dart';

ArrLookupResult _item(String source) => ArrLookupResult.fromJson({'source': source, 'title': 'Good Boys', 'year': 2024, 'tmdb_id': 5, 'tvdb_id': 7});

AddTarget _target(String name, {String? zone, bool has = false, String? problem}) => AddTarget.fromJson({
      'zone_id': zone,
      'instance': name,
      'in_library': has,
      'problem': problem,
      'profiles': problem != null ? [] : [{'id': 1, 'name': 'Any'}, {'id': 4, 'name': 'HD for $name'}],
      'root_folders': problem != null ? [] : ['/media/$name'],
      'default_profile': problem != null ? null : 4,
      'default_root': problem != null ? null : '/media/$name',
    });

Future<void> _show(WidgetTester t, String source, List<AddTarget> targets) async {
  await t.pumpWidget(MaterialApp(home: Scaffold(body: AddTitleSheet(key: UniqueKey(), item: _item(source), targets: Future.value(targets)))));
  await t.pumpAndSettle();
}

bool _enabled(WidgetTester t) => t.widget<FilledButton>(find.byType(FilledButton)).onPressed != null;

void main() {
  test('a movie is added by its TMDB id and a show by its TVDB id', () {
    expect(_item('radarr').catalogId, 5);
    expect(_item('sonarr').catalogId, 7);
    expect(ArrLookupResult.fromJson({'source': 'radarr', 'tmdb_id': 0}).catalogId, isNull);
  });

  testWidgets('starts on the first library that can take it, with its usual choices', (t) async {
    await _show(t, 'radarr', [_target('Radarr', has: true), _target('Radarr (4K)', zone: '4k')]);
    expect(find.text('Radarr (4K)'), findsOneWidget);
    expect(find.text('HD for Radarr (4K)'), findsOneWidget);
    expect(find.text('/media/Radarr (4K)'), findsOneWidget);
    expect(find.text('Episodes to get'), findsNothing);
    expect(find.text('Add and search now'), findsOneWidget);
    expect(find.text('Add only'), findsOneWidget);
    expect(_enabled(t), isTrue);
  });

  testWidgets('a show starts on future episodes, which need no search', (t) async {
    await _show(t, 'sonarr', [_target('Sonarr')]);
    expect(find.text('Add it to'), findsNothing);
    expect(find.text('Add it'), findsOneWidget);
    expect(find.text('Add and search now'), findsNothing);
    await t.tap(find.text('Future episodes only'));
    await t.pumpAndSettle();
    await t.tap(find.text('Every episode').last);
    await t.pumpAndSettle();
    expect(find.textContaining('every season at once'), findsOneWidget);
    expect(find.text('Add and search now'), findsOneWidget);
  });

  testWidgets('says why when no library can take it', (t) async {
    await _show(t, 'radarr', [_target('Radarr', has: true), _target('Radarr (4K)', zone: '4k', problem: 'It didn\'t answer in time')]);
    expect(find.text('Radarr (4K): It didn\'t answer in time'), findsOneWidget);
    expect(_enabled(t), isFalse);
  });
}
