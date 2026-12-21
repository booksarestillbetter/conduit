import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:http/http.dart' as http;

import '../storage/session_manager.dart';

/// Conduit's live WebSocket feed (`/api/ws`): the full torrent list when it connects, then
/// only the torrents that changed each second (`telemetry_delta`).
///
/// Reconnects on its own with a growing delay (1 s, 2 s, 4 s … up to a minute, with jitter),
/// which drops back to 1 s once a connection delivers a message. The app's certificate pins
/// apply here too: they're installed for every HttpClient, and the WebSocket uses one.
class LiveFeed {
  LiveFeed({required this.onFull, required this.onDelta, this.onLiveChanged});

  /// Every torrent (raw JSON maps), replacing what the app has.
  final void Function(List<Map<String, dynamic>> torrents) onFull;

  /// Torrents that changed (raw JSON maps) and compound ids that are gone.
  final void Function(List<Map<String, dynamic>> changed, List<String> removed)
  onDelta;

  /// Called when the feed goes live (true) or drops (false).
  final void Function(bool live)? onLiveChanged;

  static const Duration _minDelay = Duration(seconds: 1);
  static const Duration _maxDelay = Duration(seconds: 60);

  WebSocket? _socket;
  StreamSubscription? _sub;
  Timer? _retry;
  Duration _delay = _minDelay;
  bool _running = false;
  bool _live = false;
  final Random _random = Random();

  bool get isLive => _live;

  void start() {
    if (_running) return;
    _running = true;
    _connect();
  }

  void stop() {
    _running = false;
    _retry?.cancel();
    _retry = null;
    _sub?.cancel();
    _sub = null;
    _socket?.close();
    _socket = null;
    _setLive(false);
    _delay = _minDelay;
  }

  void _setLive(bool live) {
    if (_live == live) return;
    _live = live;
    onLiveChanged?.call(live);
  }

  Future<void> _connect() async {
    if (!_running) return;
    try {
      final base = await SessionManager.getServerUrl();
      final token = await SessionManager.getAuthToken();
      if (base == null || token == null) throw StateError('not signed in');
      // A single-use ticket, so the session token never goes in a URL.
      final res = await http
          .post(
            Uri.parse('$base/api/auth/ws-ticket'),
            headers: {'Authorization': 'Bearer $token'},
          )
          .timeout(const Duration(seconds: 10));
      if (res.statusCode != 200) {
        throw StateError('ticket refused (${res.statusCode})');
      }
      final ticket =
          (jsonDecode(res.body) as Map<String, dynamic>)['ticket'] as String;
      final wsBase = base.replaceFirst(RegExp(r'^http'), 'ws');
      final socket = await WebSocket.connect(
        '$wsBase/api/ws?ticket=${Uri.encodeQueryComponent(ticket)}',
      ).timeout(const Duration(seconds: 10));
      if (!_running) {
        socket.close();
        return;
      }
      socket.pingInterval = const Duration(seconds: 25);
      _socket = socket;
      _sub = socket.listen(
        _onMessage,
        onDone: _scheduleRetry,
        onError: (_) => _scheduleRetry(),
        cancelOnError: true,
      );
    } catch (_) {
      _scheduleRetry();
    }
  }

  void _onMessage(dynamic raw) {
    if (raw is! String) return;
    Map<String, dynamic> msg;
    try {
      msg = jsonDecode(raw) as Map<String, dynamic>;
    } catch (_) {
      return;
    }
    _delay = _minDelay;
    _setLive(true);
    switch (msg['type']) {
      case 'telemetry':
        final list = msg['torrents'];
        if (list is List) {
          onFull(list.whereType<Map<String, dynamic>>().toList());
        }
      case 'telemetry_delta':
        final changed = msg['changed'];
        final removed = msg['removed'];
        onDelta(
          changed is List
              ? changed.whereType<Map<String, dynamic>>().toList()
              : const [],
          removed is List
              ? removed.map((e) => e.toString()).toList()
              : const [],
        );
    }
  }

  void _scheduleRetry() {
    _sub?.cancel();
    _sub = null;
    _socket = null;
    _setLive(false);
    if (!_running) return;
    _retry?.cancel();
    final jitterMs = _random.nextInt(max(1, _delay.inMilliseconds ~/ 4));
    _retry = Timer(_delay + Duration(milliseconds: jitterMs), _connect);
    final doubled = _delay * 2;
    _delay = doubled > _maxDelay ? _maxDelay : doubled;
  }
}
