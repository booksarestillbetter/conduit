import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// Certificates the user has chosen to trust, one per server (host and port).
///
/// The app used to accept every certificate, so anyone on the same Wi-Fi could read the
/// password and sign-in token. Now a certificate the system doesn't trust (such as a home
/// server's self-signed one) is accepted only if the user has confirmed its SHA-256
/// fingerprint for that exact server. If the server's certificate changes, the app stops
/// trusting it until the user confirms the new one.
class CertPins {
  static const _prefsKey = 'trusted_cert_pins_v1';
  static Map<String, String> _pins = {};

  static String _key(String host, int port) => '${host.toLowerCase()}:$port';

  /// SHA-256 of the certificate, as colon-separated hex pairs.
  static String fingerprint(X509Certificate cert) {
    final digest = sha256.convert(cert.der).bytes;
    return digest.map((b) => b.toRadixString(16).padLeft(2, '0').toUpperCase()).join(':');
  }

  static Future<void> load() async {
    final prefs = await SharedPreferences.getInstance();
    final raw = prefs.getString(_prefsKey);
    if (raw == null) return;
    try {
      _pins = Map<String, String>.from(jsonDecode(raw) as Map);
    } catch (_) {
      _pins = {};
    }
  }

  static bool isTrusted(X509Certificate cert, String host, int port) {
    final pinned = _pins[_key(host, port)];
    return pinned != null && pinned == fingerprint(cert);
  }

  static Future<void> trust(String host, int port, String fingerprint) async {
    _pins[_key(host, port)] = fingerprint;
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(_prefsKey, jsonEncode(_pins));
  }

  static Future<void> forget(String host, int port) async {
    _pins.remove(_key(host, port));
    final prefs = await SharedPreferences.getInstance();
    await prefs.setString(_prefsKey, jsonEncode(_pins));
  }

  /// Fetches the certificate a server presents, without trusting it, so its fingerprint can be
  /// shown to the user. Returns null if the server can't be reached or the system already
  /// trusts it.
  static Future<X509Certificate?> fetchUntrusted(String host, int port) async {
    X509Certificate? seen;
    try {
      final socket = await SecureSocket.connect(
        host,
        port,
        timeout: const Duration(seconds: 8),
        onBadCertificate: (cert) {
          seen = cert;
          return false;
        },
      );
      socket.destroy();
      return null;
    } catch (_) {
      return seen;
    }
  }

  /// True for the errors a certificate the system doesn't trust produces.
  static bool looksLikeCertError(Object error) {
    final text = error.toString();
    return error is HandshakeException ||
        text.contains('CERTIFICATE_VERIFY_FAILED') ||
        text.contains('HandshakeException');
  }
}

/// Uses the system's certificate checks, plus the certificates the user chose to trust.
class ConduitHttpOverrides extends HttpOverrides {
  @override
  HttpClient createHttpClient(SecurityContext? context) {
    return super.createHttpClient(context)
      ..badCertificateCallback = (X509Certificate cert, String host, int port) => CertPins.isTrusted(cert, host, port);
  }
}
