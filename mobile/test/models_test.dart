import 'package:flutter_test/flutter_test.dart';
import 'package:conduit_mobile/core/models/circuit_breaker.dart';
import 'package:conduit_mobile/core/models/torrent.dart';

void main() {
  test('circuit breaker reads the server field names', () {
    final cb = CircuitBreakerStatus.fromJson({
      'host': 'tracker.example',
      'is_circuit_broken': true,
      'error_torrents': 4,
      'total_torrents': 10,
      'error_ratio': 0.4,
      'last_announce_succeeded': false,
      'last_announce_result': 'Connection refused',
      'active_probe_id': 'node:12',
    });
    expect(cb.trackerHost, 'tracker.example');
    expect(cb.isBroken, isTrue);
    expect(cb.failureCount, 4);
    expect(cb.totalSwarms, 10);
    expect(cb.failureRatio, 0.4);
    expect(cb.reason, 'Connection refused');
    expect(cb.canaryTorrentId, 'node:12');
  });

  test('a magnet link with no metadata yet is not complete', () {
    final t = Torrent.fromJson({'compound_id': 'n:1', 'name': 'x', 'total_size': 0, 'percent_done': 0.0});
    expect(t.isComplete, isFalse);
    final done = Torrent.fromJson({'compound_id': 'n:2', 'name': 'y', 'total_size': 100, 'percent_done': 1.0});
    expect(done.isComplete, isTrue);
  });
}
