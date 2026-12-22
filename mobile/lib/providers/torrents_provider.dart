import 'dart:async';
import 'package:material_ui/material_ui.dart';
import '../core/models/torrent.dart';
import '../core/network/api_client.dart';
import '../core/network/live_feed.dart';

class TorrentsProvider extends ChangeNotifier {
  List<Torrent> _torrents = [];
  bool _isLoading = false;
  String _selectedNode = 'all';
  String _selectedStatus = 'all'; // all, downloading, seeding, active, idle, queued, checking, paused, circuit_broken, error
  String _searchQuery = '';
  Timer? _pollTimer;
  late final LiveFeed _feed = LiveFeed(
    onFull: (list) {
      _torrents = list.map(Torrent.fromJson).toList();
      _isLoading = false;
      notifyListeners();
    },
    onDelta: applyDelta,
  );

  /// True while the live feed is connected (then the list updates every second without polling).
  bool get isLive => _feed.isLive;

  /// Changed torrents replace theirs (new ones are added) and removed ones leave. Unchanged
  /// torrents keep the same object, so their cards aren't rebuilt.
  @visibleForTesting
  void applyFull(List<Map<String, dynamic>> list) => _feed.onFull(list);

  @visibleForTesting
  void applyDelta(List<Map<String, dynamic>> changed, List<String> removed) {
    if (changed.isEmpty && removed.isEmpty) return;
    final gone = removed.toSet();
    final updates = {for (final m in changed) (m['compound_id'] ?? '').toString(): m};
    final next = <Torrent>[];
    for (final t in _torrents) {
      if (gone.contains(t.compoundId)) continue;
      final m = updates.remove(t.compoundId);
      next.add(m != null ? Torrent.fromJson(m) : t);
    }
    next.addAll(updates.values.map(Torrent.fromJson));
    _torrents = next;
    notifyListeners();
  }

  List<Torrent> get rawTorrents => _torrents;
  bool get isLoading => _isLoading;
  bool get isPolling => _pollTimer != null;
  String get selectedNode => _selectedNode;
  String get selectedStatus => _selectedStatus;
  String get searchQuery => _searchQuery;

  List<Torrent> get filteredTorrents {
    return _torrents.where((t) {
      // Node filter
      if (_selectedNode != 'all' && t.node != _selectedNode) {
        return false;
      }

      // Status filter
      if (_selectedStatus == 'downloading' && !t.isDownloading) return false;
      if (_selectedStatus == 'seeding' && !t.isSeeding) return false;
      if (_selectedStatus == 'paused' && !t.isPaused) return false;
      if (_selectedStatus == 'active' && !t.isActive) return false;
      if (_selectedStatus == 'idle' && !t.isIdle) return false;
      if (_selectedStatus == 'queued' && !t.isQueued) return false;
      if (_selectedStatus == 'checking' && !t.isChecking) return false;
      if (_selectedStatus == 'circuit_broken' && !t.isCircuitBroken) return false;
      if (_selectedStatus == 'error' && !t.hasError) return false;

      // Search query
      if (_searchQuery.isNotEmpty) {
        final query = _searchQuery.toLowerCase();
        final nameMatches = t.name.toLowerCase().contains(query) || nameMatchesWords(t.name, query);
        final hashMatches = t.hashString?.toLowerCase().contains(query) ?? false;
        final dirMatches = t.downloadDir?.toLowerCase().contains(query) ?? false;
        return nameMatches || hashMatches || dirMatches;
      }

      return true;
    }).toList();
  }

  void setSelectedNode(String node) {
    _selectedNode = node;
    notifyListeners();
  }

  void setSelectedStatus(String status) {
    _selectedStatus = status;
    notifyListeners();
  }

  void setSearchQuery(String query) {
    _searchQuery = query;
    notifyListeners();
  }

  /// Live updates from the WebSocket feed; the 10 s poll only runs while the feed is down.
  void startPolling() {
    _pollTimer?.cancel();
    fetchTorrents();
    _feed.start();
    _pollTimer = Timer.periodic(const Duration(seconds: 10), (_) {
      if (!_feed.isLive) {
        fetchTorrents(silent: true);
      }
    });
  }

  void stopPolling() {
    _pollTimer?.cancel();
    _pollTimer = null;
    _feed.stop();
  }

  Future<void> fetchTorrents({bool silent = false}) async {
    if (!silent) {
      _isLoading = true;
      notifyListeners();
    }

    try {
      final list = await ApiClient.getTorrents(node: _selectedNode);
      _torrents = list;
    } catch (e) {
      // Keep existing list on transient network error
    } finally {
      _isLoading = false;
      notifyListeners();
    }
  }

  Future<bool> startTorrent(String compoundId) async {
    final ok = await ApiClient.startTorrent(compoundId);
    if (ok) fetchTorrents(silent: true);
    return ok;
  }

  Future<bool> stopTorrent(String compoundId) async {
    final ok = await ApiClient.stopTorrent(compoundId);
    if (ok) fetchTorrents(silent: true);
    return ok;
  }

  Future<bool> deleteTorrent(String compoundId, {bool deleteFiles = false}) async {
    final ok = await ApiClient.deleteTorrent(compoundId, deleteFiles: deleteFiles);
    if (ok) fetchTorrents(silent: true);
    return ok;
  }

  Future<bool> moveQueue(String compoundId, String direction) async {
    final ok = await ApiClient.moveQueue(compoundId, direction);
    if (ok) fetchTorrents(silent: true);
    return ok;
  }

  Future<bool> toggleSequential(String compoundId, bool currentVal) async {
    final ok = await ApiClient.setSequential(compoundId, !currentVal);
    if (ok) fetchTorrents(silent: true);
    return ok;
  }

  Future<bool> reannounce(String compoundId) async {
    final ok = await ApiClient.reannounce(compoundId);
    if (ok) fetchTorrents(silent: true);
    return ok;
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    _feed.stop();
    super.dispose();
  }
}

/// Release names put dots, dashes or underscores between words, so "the man" should find
/// `The.Man.with.the.Bag`: the search's words must appear in order, the last one as a prefix.
bool nameMatchesWords(String name, String search) {
  List<String> words(String v) =>
      v.toLowerCase().split(RegExp(r'[^\p{L}\p{N}]+', unicode: true)).where((w) => w.isNotEmpty).toList();
  final want = words(search);
  if (want.isEmpty) return false;
  return ' ${words(name).join(' ')} '.contains(' ${want.join(' ')}');
}
