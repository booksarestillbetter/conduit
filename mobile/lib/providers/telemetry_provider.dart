import 'dart:async';
import 'package:material_ui/material_ui.dart';
import '../core/network/websocket_client.dart';
import '../core/network/api_client.dart';
import '../core/models/cluster_stats.dart';

class TelemetryProvider extends ChangeNotifier {
  final ConduitWebSocketClient _wsClient = ConduitWebSocketClient();
  StreamSubscription? _subscription;

  ClusterStats _stats = ClusterStats.empty();
  bool _isConnected = false;
  final List<BandwidthPoint> _rollingHistory = [];

  ClusterStats get stats => _stats;
  bool get isConnected => _isConnected;
  List<BandwidthPoint> get rollingHistory => List.unmodifiable(_rollingHistory);

  void startListening() {
    _subscription?.cancel();
    _wsClient.connect();

    _subscription = _wsClient.stream.listen((event) {
      final type = event['type']?.toString();

      if (type == 'connection_status') {
        _isConnected = event['connected'] == true;
        notifyListeners();
      } else if (type == 'telemetry' || type == 'metrics' || type == 'stats') {
        _isConnected = true;
        // The server sends {"type":"telemetry","stats":{...},"torrents":[...]}. The stats
        // carry speeds and nodes; the per-status counts come from the torrent list.
        final rawStats = event['stats'] ?? event['data'] ?? event;
        if (rawStats is Map<String, dynamic>) {
          final merged = Map<String, dynamic>.from(rawStats);
          final torrents = event['torrents'];
          if (torrents is List) {
            int downloading = 0, seeding = 0, paused = 0, errors = 0, active = 0;
            for (final t in torrents.whereType<Map>()) {
              final status = t['status']?.toString() ?? '';
              if (status == 'downloading') downloading++;
              if (status == 'seeding') seeding++;
              if (status == 'stopped' || status == 'paused') paused++;
              if ((t['error'] as num? ?? 0) > 0) errors++;
              if ((t['rate_download'] as num? ?? 0) > 0 || (t['rate_upload'] as num? ?? 0) > 0) active++;
            }
            merged['total_torrent_count'] ??= torrents.length;
            merged['downloading_count'] ??= downloading;
            merged['seeding_count'] ??= seeding;
            merged['paused_count'] ??= paused;
            merged['error_count'] ??= errors;
            merged['active_torrent_count'] ??= active;
          }
          final nodes = rawStats['nodes'];
          if (nodes is List && merged['alt_speed_enabled'] == null) {
            merged['alt_speed_enabled'] = nodes.whereType<Map>().any((n) => n['alt_speed_enabled'] == true);
          }
          _stats = ClusterStats.fromJson(merged);

          // Add point to rolling history (cap at 300 points = 5 minutes)
          _rollingHistory.add(BandwidthPoint(
            timestamp: DateTime.now(),
            downloadSpeed: _stats.totalDownloadRate,
            uploadSpeed: _stats.totalUploadRate,
          ));

          if (_rollingHistory.length > 300) {
            _rollingHistory.removeRange(0, _rollingHistory.length - 300);
          }

          notifyListeners();
        }
      }
    });
  }

  Future<void> toggleTurtleMode() async {
    final next = !_stats.altSpeedEnabled;
    final ok = await ApiClient.toggleTurtleMode(next);
    if (ok) {
      _stats = ClusterStats(
        totalDownloadRate: _stats.totalDownloadRate,
        totalUploadRate: _stats.totalUploadRate,
        activeTorrentCount: _stats.activeTorrentCount,
        totalTorrentCount: _stats.totalTorrentCount,
        downloadingCount: _stats.downloadingCount,
        seedingCount: _stats.seedingCount,
        pausedCount: _stats.pausedCount,
        errorCount: _stats.errorCount,
        altSpeedEnabled: next,
        bandwidthHistory: _stats.bandwidthHistory,
      );
      notifyListeners();
    }
  }

  /// [notify] is false when called while a screen is being torn down (no rebuilds then).
  void stopListening({bool notify = true}) {
    _subscription?.cancel();
    _subscription = null;
    _wsClient.disconnect();
    _isConnected = false;
    if (notify) notifyListeners();
  }

  @override
  void dispose() {
    _subscription?.cancel();
    _wsClient.dispose();
    super.dispose();
  }
}
