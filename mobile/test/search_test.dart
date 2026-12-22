import 'package:conduit_mobile/providers/torrents_provider.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('spaces match the dots in release names', () {
    const name = 'The.Man.with.the.Bag.2026.1080p.AMZN.WEB-DL.DDP5.1.Atmos.H.264-FLUX';
    expect(nameMatchesWords(name, 'the man'), isTrue);
    expect(nameMatchesWords(name, 'man with the ba'), isTrue);
    expect(nameMatchesWords(name, 'the bag man'), isFalse);
    expect(nameMatchesWords(name, 'an with'), isFalse);
    expect(nameMatchesWords(name, '  '), isFalse);
  });
}
