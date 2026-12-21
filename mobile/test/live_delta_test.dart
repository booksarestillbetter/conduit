import 'package:flutter_test/flutter_test.dart';
import 'package:conduit_mobile/providers/torrents_provider.dart';

Map<String, dynamic> t(String id, {int rate = 0}) =>
    {'compound_id': id, 'node': id.split(':').first, 'id': 1, 'name': 'Torrent $id', 'rate_download': rate};

void main() {
  test('a delta replaces only changed torrents and keeps the others as the same objects', () {
    final p = TorrentsProvider();
    p.applyFull([t('a:1'), t('a:2'), t('a:3')]);
    final before = List.of(p.rawTorrents);

    p.applyDelta([t('a:2', rate: 500), t('b:9')], ['a:3']);

    final ids = p.rawTorrents.map((x) => x.compoundId).toList();
    expect(ids, ['a:1', 'a:2', 'b:9']);
    expect(identical(p.rawTorrents[0], before[0]), isTrue);
    expect(identical(p.rawTorrents[1], before[1]), isFalse);
    p.dispose();
  });
}
