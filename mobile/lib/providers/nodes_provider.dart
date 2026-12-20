import 'dart:async';
import 'package:material_ui/material_ui.dart';
import '../core/models/node.dart';
import '../core/models/circuit_breaker.dart';
import '../core/models/media_grab.dart';
import '../core/models/zone.dart';
import '../core/network/api_client.dart';

class NodesProvider extends ChangeNotifier {
  List<TransmissionNode> _nodes = [];
  List<CircuitBreakerStatus> _circuitBreakers = [];
  List<MediaGrab> _mediaGrabs = [];
  List<MediaGrab> _ghostGrabs = [];
  List<ZoneConfig> _zones = [];
  String? _activeZone;
  bool _isLoading = false;
  Timer? _refreshTimer;

  List<TransmissionNode> get nodes => _nodes;
  List<CircuitBreakerStatus> get circuitBreakers => _circuitBreakers;
  List<MediaGrab> get mediaGrabs => _mediaGrabs;
  List<MediaGrab> get ghostGrabs => _ghostGrabs;
  List<ZoneConfig> get zones => _zones;
  String? get activeZone => _activeZone;
  bool get isLoading => _isLoading;
  bool get isRefreshing => _refreshTimer != null;

  void setActiveZone(String? zoneId) {
    _activeZone = zoneId;
    notifyListeners();
    fetchAll();
  }

  void startRefreshing() {
    _refreshTimer?.cancel();
    fetchAll();
    _refreshTimer = Timer.periodic(const Duration(seconds: 15), (_) {
      fetchAll(silent: true);
    });
  }

  void stopRefreshing() {
    _refreshTimer?.cancel();
    _refreshTimer = null;
  }

  bool _fetching = false;
  bool _disposed = false;

  Future<void> fetchAll({bool silent = false}) async {
    // A slow server could otherwise pile up a new round on every tick.
    if (_fetching || _disposed) return;
    _fetching = true;
    if (!silent && _nodes.isEmpty && _mediaGrabs.isEmpty) {
      _isLoading = true;
      notifyListeners();
    }

    // All at once, each on its own, so one failure or empty answer doesn't wipe the others.
    Future<void> load(String what, Future<void> Function() f) async {
      try {
        await f();
      } catch (e) {
        debugPrint('[NodesProvider] Error fetching $what: $e');
      }
    }

    await Future.wait([
      load('nodes', () async => _nodes = await ApiClient.getNodes()),
      load('circuit breakers', () async => _circuitBreakers = await ApiClient.getCircuitBreakers()),
      load('pipeline', () async => _mediaGrabs = await ApiClient.getMediaGrabs(zone: _activeZone)),
      load('ghost archive', () async => _ghostGrabs = await ApiClient.getGhostArchive(zone: _activeZone, limit: 100)),
      load('zones', () async {
        final settings = await ApiClient.getSettings();
        if (settings['zones'] is List) {
          _zones = (settings['zones'] as List)
              .map((e) => ZoneConfig.fromJson(e as Map<String, dynamic>))
              .toList();
        }
      }),
    ]);

    _fetching = false;
    if (_disposed) return;
    _isLoading = false;
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    stopRefreshing();
    super.dispose();
  }

  Future<bool> triggerResearch(String grabId) async {
    final ok = await ApiClient.triggerResearch(grabId);
    if (ok) fetchAll(silent: true);
    return ok;
  }

  Future<bool> deletePipelineItem(String grabId) async {
    final ok = await ApiClient.deletePipelineItem(grabId);
    if (ok) fetchAll(silent: true);
    return ok;
  }
}
