import 'package:flutter_test/flutter_test.dart';
import 'package:conduit_mobile/core/models/notice.dart';
import 'package:conduit_mobile/core/models/overview.dart';
import 'package:conduit_mobile/core/utils/release_name.dart';

void main() {
  test('reads the bell and its count', () {
    final list = NoticeList.fromJson({
      'open': [
        {'id': 3, 'kind': 'match', 'status': 'open', 'title': 'Paws.2024.1080p.WEB.mkv', 'message': 'Pick what it is', 'app': 'radarr', 'zone_id': null, 'instance': 'Radarr', 'opened_at': '2026-12-21T20:00:00Z', 'read': false},
        {'id': 4, 'kind': 'service', 'status': 'open', 'title': 'Lidarr', 'message': 'down', 'app': 'lidarr', 'opened_at': '2026-12-21T20:00:00Z', 'read': true},
      ],
      'history': [
        {'id': 1, 'kind': 'info', 'status': 'resolved', 'title': 'Done', 'message': '', 'opened_at': '2026-12-21T19:00:00Z', 'closed_at': '2026-12-21T19:05:00Z', 'read': true},
      ],
      'unread': 1,
    });
    expect(list.open.length, 2);
    expect(list.open.first.canPick, isTrue);
    expect(list.open.last.canPick, isFalse, reason: 'music is matched in Lidarr');
    expect(list.history.single.closedAt, isNotNull);
    expect(list.unread, 1);

    final o = PlatformOverview.fromJson({'attention': {'open': 2, 'unread': 1, 'can_fix': true}});
    expect(o.attention?.open, 2);
    expect(o.attention?.canFix, isTrue);
    expect(PlatformOverview.fromJson({}).attention, isNull, reason: 'accounts without the bell get no count');
  });

  test('reads release names like the web picker', () {
    expect(searchFrom('Barkfast.Club.1985.1080p.BluRay.x264-DOG.mkv'), 'Barkfast Club');
    expect(searchFrom('Good.Boys.S02E03E04.720p.WEB'), 'Good Boys');
    expect(yearOf('Barkfast.Club.1985.1080p'), 1985);
    expect(yearOf('2001.A.Dog.Odyssey.720p'), isNull, reason: 'a year at the start is part of the title');
    expect(seasonOf('Good.Boys.S02E03E04.720p'), '02');
    expect(episodesOf('Good.Boys.S02E03E04.720p'), '3, 4');
    expect(episodesOf('Good.Boys.S02.720p'), '');

    final items = [(t: 'Paws', y: 1975), (t: 'Paws', y: 2024), (t: 'Paws & Claws', y: 2024)];
    expect(bestMatch(items, 'Paws.2024.1080p.WEB.mkv', (i) => i.t, (i) => i.y)?.y, 2024);
    expect(bestMatch(items, 'Paws.1080p.WEB.mkv', (i) => i.t, (i) => i.y), isNull, reason: 'two by that name and no year');
    expect(bestMatch(items, 'Paws.and.Claws.2024.WEB', (i) => i.t, (i) => i.y)?.t, 'Paws & Claws');
  });
}
