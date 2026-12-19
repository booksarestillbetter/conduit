import 'dart:async';
import 'dart:convert';
import 'package:web_socket_channel/web_socket_channel.dart';
import '../storage/session_manager.dart';
import 'api_client.dart';

class ConduitWebSocketClient {
  static const Duration _minBackoff = Duration(seconds: 1);
  static const Duration _maxBackoff = Duration(seconds: 30);

  WebSocketChannel? _channel;
  StreamSubscription? _subscription;
  final StreamController<Map<String, dynamic>> _streamController =
      StreamController<Map<String, dynamic>>.broadcast();
  bool _isConnecting = false;
  bool _isConnected = false;
  // True between connect() and disconnect(). Reconnects happen only while it is set, so
  // disconnecting (sign-out, leaving the screen) really stops.
  bool _wanted = false;
  bool _disposed = false;
  Duration _backoff = _minBackoff;
  Timer? _reconnectTimer;

  Stream<Map<String, dynamic>> get stream => _streamController.stream;
  bool get isConnected => _isConnected;

  void _emit(Map<String, dynamic> event) {
    if (!_disposed && !_streamController.isClosed) _streamController.add(event);
  }

  Future<void> connect() async {
    _wanted = true;
    if (_isConnecting || _isConnected || _disposed) return;
    _isConnecting = true;

    try {
      final serverUrl = await SessionManager.getServerUrl();
      if (serverUrl == null || !_wanted) {
        _isConnecting = false;
        return;
      }

      // 1. Issue a short-lived WS ticket via REST
      final ticket = await ApiClient.issueWsTicket();
      if (!_wanted) {
        _isConnecting = false;
        return;
      }

      // 2. Convert http:// / https:// to ws:// / wss://
      var wsBase = serverUrl;
      if (wsBase.startsWith('https://')) {
        wsBase = 'wss://${wsBase.substring(8)}';
      } else if (wsBase.startsWith('http://')) {
        wsBase = 'ws://${wsBase.substring(7)}';
      }

      final wsUri = Uri.parse('$wsBase/api/ws').replace(queryParameters: {'ticket': ticket});

      final channel = WebSocketChannel.connect(wsUri);
      _channel = channel;
      _isConnected = true;
      _isConnecting = false;

      _emit({'type': 'connection_status', 'connected': true});

      _subscription = channel.stream.listen(
        (message) {
          // A message arrived, so the connection really works: start the next outage's
          // backoff from the bottom again.
          _backoff = _minBackoff;
          try {
            final decoded = jsonDecode(message.toString()) as Map<String, dynamic>;
            _emit(decoded);
          } catch (e) {
            // Ignore malformed ping frames
          }
        },
        onError: (error) {
          if (identical(_channel, channel)) _handleDisconnect();
        },
        onDone: () {
          if (identical(_channel, channel)) _handleDisconnect();
        },
      );
    } catch (e) {
      _handleDisconnect();
    }
  }

  void _handleDisconnect() {
    _isConnected = false;
    _isConnecting = false;
    _subscription?.cancel();
    _subscription = null;
    _channel = null;
    _emit({'type': 'connection_status', 'connected': false});

    _reconnectTimer?.cancel();
    if (!_wanted || _disposed) return;
    final wait = _backoff;
    _backoff = Duration(milliseconds: (_backoff.inMilliseconds * 2).clamp(0, _maxBackoff.inMilliseconds));
    _reconnectTimer = Timer(wait, () {
      if (_wanted && !_disposed) connect();
    });
  }

  void disconnect() {
    _wanted = false;
    _reconnectTimer?.cancel();
    _reconnectTimer = null;
    final channel = _channel;
    _channel = null;
    _subscription?.cancel();
    _subscription = null;
    channel?.sink.close();
    _isConnected = false;
    _isConnecting = false;
    _backoff = _minBackoff;
    _emit({'type': 'connection_status', 'connected': false});
  }

  void dispose() {
    disconnect();
    _disposed = true;
    _streamController.close();
  }
}
