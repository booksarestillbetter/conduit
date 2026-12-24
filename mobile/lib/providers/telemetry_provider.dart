import 'dart:async';
import 'dart:math';
import 'package:material_ui/material_ui.dart';
import '../core/network/api_client.dart';
import '../core/models/cluster_stats.dart';
import '../core/models/overview.dart';

/// The platform's health for the app's first screen.
///
/// It asks the server for a small overview every few seconds rather than using the web app's
/// live stream, which carries every torrent every second (megabytes a second on a big
/// install, far too much for a phone). Bandwidth history comes from the server, so the chart
/// has hours of context as soon as it opens; live readings are added to its end.
class TelemetryProvider extends ChangeNotifier {
  static const Duration _pollEvery = Duration(seconds: 5);
  static const Duration _historyEvery = Duration(minutes: 1);
  static const Duration _pollLiveEvery = Duration(seconds: 2);

  /// Choices for the chart's time range, in hours. [live] is the last few minutes, as they happen.
  static const int live = 0;
  static const Duration liveSpan = Duration(minutes: 5);
  static const List<int> historyRanges = [live, 1, 6, 24, 72];

  Timer? _pollTimer;
  Timer? _historyTimer;
  bool _polling = false;
  bool _wanted = false;

  PlatformOverview? _overview;
  DateTime? _lastUpdate;
  String? _error;
  bool _isConnected = false;

  int _historyHours = 6;
  List<BandwidthPoint> _serverHistory = [];
  final List<BandwidthPoint> _liveTail = [];
  bool _historyLoading = false;

  PlatformOverview? get overview => _overview;
  DateTime? get lastUpdate => _lastUpdate;
  String? get error => _error;
  bool get isConnected => _isConnected;
  bool get isPolling => _pollTimer != null;
  int get historyHours => _historyHours;
  bool get historyLoading => _historyLoading;

  /// Server history followed by readings taken since it was loaded.
  List<BandwidthPoint> get bandwidthHistory {
    final lastServer = _serverHistory.isEmpty ? null : _serverHistory.last.timestamp;
    final tail = lastServer == null ? _liveTail : _liveTail.where((p) => p.timestamp.isAfter(lastServer));
    final all = [..._serverHistory, ...tail];
    if (_historyHours != live || all.isEmpty) return List.unmodifiable(all);
    final from = all.last.timestamp.subtract(liveSpan);
    return List.unmodifiable(all.where((p) => !p.timestamp.isBefore(from)));
  }

  /// Kept for the turtle button and older screens.
  ClusterStats get stats {
    final o = _overview;
    if (o == null) return ClusterStats.empty();
    return ClusterStats(
      totalDownloadRate: o.downloadSpeed,
      totalUploadRate: o.uploadSpeed,
      activeTorrentCount: o.counts.active,
      totalTorrentCount: o.counts.total,
      downloadingCount: o.counts.downloading,
      seedingCount: o.counts.seeding,
      pausedCount: o.counts.paused,
      errorCount: o.counts.errors,
      altSpeedEnabled: turtleMode,
      bandwidthHistory: const [],
    );
  }

  /// Whether the chart is on screen. The live range only reads faster while it is.
  bool _chartVisible = true;
  set chartVisible(bool visible) {
    if (visible == _chartVisible) return;
    _chartVisible = visible;
    if (_historyHours == live) _schedulePoll();
  }

  void _schedulePoll() {
    if (!_wanted) return;
    _pollTimer?.cancel();
    _pollTimer = Timer.periodic(_historyHours == live && _chartVisible ? _pollLiveEvery : _pollEvery, (_) => _poll());
  }

  void startListening() {
    _wanted = true;
    _historyTimer?.cancel();
    refresh();
    loadHistory();
    _schedulePoll();
    _historyTimer = Timer.periodic(_historyEvery, (_) => loadHistory(quiet: true));
  }

  /// [notify] is false when called while a screen is being torn down (no rebuilds then).
  void stopListening({bool notify = true}) {
    _wanted = false;
    _pollTimer?.cancel();
    _pollTimer = null;
    _historyTimer?.cancel();
    _historyTimer = null;
    _isConnected = false;
    if (notify) notifyListeners();
  }

  Future<void> refresh() => Future.wait([_poll(), loadHistory(quiet: true)]);

  Future<void> _poll() async {
    if (_polling || !_wanted) return;
    _polling = true;
    try {
      final o = await ApiClient.getOverview();
      if (!_wanted) return;
      _overview = o;
      _lastUpdate = DateTime.now();
      _error = null;
      _isConnected = true;
      _liveTail.add(BandwidthPoint(timestamp: _lastUpdate!, downloadSpeed: o.downloadSpeed, uploadSpeed: o.uploadSpeed));
      if (_liveTail.length > 720) _liveTail.removeRange(0, _liveTail.length - 720);
    } catch (e) {
      _isConnected = false;
      _error = e.toString().replaceAll('Exception: ', '');
    } finally {
      _polling = false;
      if (_wanted) notifyListeners();
    }
  }

  void setHistoryHours(int hours) {
    if (hours == _historyHours) return;
    _historyHours = hours;
    _serverHistory = [];
    _schedulePoll();
    notifyListeners();
    loadHistory();
  }

  Future<void> loadHistory({bool quiet = false}) async {
    if (!quiet) {
      _historyLoading = true;
      notifyListeners();
    }
    try {
      final hours = _historyHours;
      final points = await ApiClient.getBandwidthHistory(max(1, hours));
      if (hours == _historyHours) _serverHistory = points;
    } catch (_) {
      // Keep what we have; the next load tries again.
    } finally {
      _historyLoading = false;
      if (_wanted || !quiet) notifyListeners();
    }
  }

  /// What the user just asked for. The fetchers report the change on their next poll, so until
  /// they agree (or 30 s pass) this wins over the overview, and the button doesn't flip back.
  bool? _turtleWanted;
  DateTime? _turtleWantedAt;

  bool get turtleMode {
    final reported = _overview?.altSpeedEnabled ?? false;
    final wanted = _turtleWanted;
    if (wanted == null) return reported;
    if (reported == wanted || DateTime.now().difference(_turtleWantedAt!) > const Duration(seconds: 30)) {
      _turtleWanted = null;
      return reported;
    }
    return wanted;
  }

  /// Turns turtle mode (the fetchers' alternative, slower speed limits) on or off for every
  /// fetcher. Returns whether the server accepted it.
  Future<bool> setTurtleMode(bool enabled) async {
    bool ok;
    try {
      ok = await ApiClient.toggleTurtleMode(enabled);
    } catch (_) {
      ok = false;
    }
    if (ok) {
      _turtleWanted = enabled;
      _turtleWantedAt = DateTime.now();
      notifyListeners();
    }
    return ok;
  }

  Future<bool> toggleTurtleMode() => setTurtleMode(!turtleMode);

  @override
  void dispose() {
    _wanted = false;
    _pollTimer?.cancel();
    _historyTimer?.cancel();
    super.dispose();
  }
}
