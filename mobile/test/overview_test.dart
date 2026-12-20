import 'package:flutter_test/flutter_test.dart';
import 'package:conduit_mobile/core/models/overview.dart';
import 'package:conduit_mobile/core/models/search_result.dart';

void main() {
  test('reads the server overview', () {
    final o = PlatformOverview.fromJson({
      'overall_status': 'warning',
      'counts': {'total': 10, 'downloading': 2, 'seeding': 7, 'active': 3, 'idle': 6, 'queued': 1, 'checking': 0, 'paused': 0, 'errors': 1},
      'total_download_speed': 1000,
      'total_upload_speed': 2000,
      'total_size_bytes': 5,
      'alt_speed_enabled': true,
      'min_free_space_bytes': 50,
      'nodes': [
        {'name': 'a', 'client_type': 'transmission', 'connected': true, 'latency_ms': 4, 'free_space_bytes': 10, 'low_space': true, 'torrents': 5, 'errors': 0, 'rate_download': 1, 'rate_upload': 2, 'alt_speed_enabled': true},
        {'name': 'b', 'client_type': 'synapse', 'connected': false, 'latency_ms': 0, 'free_space_bytes': 0, 'low_space': false, 'torrents': 0, 'errors': 0, 'rate_download': 0, 'rate_upload': 0, 'alt_speed_enabled': false},
      ],
      'total_trackers': 3,
      'circuit_breakers': [
        {'host': 'tracker.example.org', 'state': 'half_open_canary', 'total_torrents': 4, 'error_torrents': 4},
      ],
      'engines_total': 18,
      'engine_problems': [
        {'name': 'arr_stats_poller', 'state': 'degraded', 'last_error': 'Lidarr down'},
      ],
    });
    expect(o.counts.seeding, 7);
    expect(o.counts.idle, 6);
    expect(o.onlineNodes, 1);
    expect(o.nodes.first.lowSpace, isTrue);
    expect(o.altSpeedEnabled, isTrue);
    expect(o.circuitBreakers.single.stateLabel, 'Testing');
    expect(o.engineProblems.single.lastError, 'Lidarr down');
  });

  test('an empty overview has safe defaults', () {
    final o = PlatformOverview.fromJson({});
    expect(o.counts.total, 0);
    expect(o.nodes, isEmpty);
    expect(o.overallStatus, 'unknown');
  });

  test('reads search results', () {
    final r = UniversalSearchResult.fromJson({
      'query': 'dune',
      'torrents': [],
      'history': {'grabs': [{}, {}], 'scrobbles': [{}], 'ombi_requests': []},
      'sonarr': [],
      'radarr': [
        {'source': 'radarr', 'node_name': 'Radarr', 'in_library': false, 'title': 'Dune', 'year': 2021, 'open_url': 'https://radarr.example.com/add/new?term=Dune'},
      ],
      'warnings': ['Sonarr timed out'],
    });
    expect(r.movies.single.inLibrary, isFalse);
    expect(r.movies.single.year, 2021);
    expect(r.pastGrabs, 2);
    expect(r.plays, 1);
    expect(r.warnings.single, 'Sonarr timed out');
    expect(r.isEmpty, isFalse);
  });
}
