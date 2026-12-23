import 'dart:async';
import 'dart:convert';
import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:local_auth/local_auth.dart';
import '../core/security/pin_hash.dart';

/// Where the lock's settings are kept. Replaced in tests.
abstract class LockStore {
  Future<String?> read();
  Future<void> write(String value);
  Future<void> clear();
}

class KeystoreLockStore implements LockStore {
  static const String _key = 'conduit_app_lock';
  static const FlutterSecureStorage _storage = FlutterSecureStorage(
    iOptions: IOSOptions(accessibility: KeychainAccessibility.first_unlock_this_device),
  );

  @override
  Future<String?> read() => _storage.read(key: _key);
  @override
  Future<void> write(String value) => _storage.write(key: _key, value: value);
  @override
  Future<void> clear() => _storage.delete(key: _key);
}

/// Fingerprint or face, as the phone offers it. Replaced in tests.
class PhoneAuth {
  final LocalAuthentication _auth = LocalAuthentication();

  Future<bool> hasBiometrics() async {
    try {
      return await _auth.canCheckBiometrics && (await _auth.getAvailableBiometrics()).isNotEmpty;
    } catch (_) {
      return false;
    }
  }

  /// Null when it worked, otherwise what to show ('' when the person just cancelled).
  Future<String?> ask({required String reason, required bool biometricOnly}) async {
    try {
      final ok = await _auth.authenticate(
        localizedReason: reason,
        biometricOnly: biometricOnly,
        persistAcrossBackgrounding: true,
      );
      return ok ? null : 'Not recognised. Try again.';
    } on LocalAuthException catch (e) {
      return switch (e.code) {
        LocalAuthExceptionCode.temporaryLockout ||
        LocalAuthExceptionCode.biometricLockout => 'Too many tries. Wait a moment, or unlock your phone again first.',
        LocalAuthExceptionCode.noBiometricsEnrolled ||
        LocalAuthExceptionCode.noBiometricHardware ||
        LocalAuthExceptionCode.noCredentialsSet => 'This phone has no fingerprint, face or screen lock set up.',
        _ => '',
      };
    } catch (_) {
      return "The phone's unlock isn't available right now.";
    }
  }
}

/// Locks the app behind a fingerprint or face, a PIN, or both.
class AppLockProvider extends ChangeNotifier with WidgetsBindingObserver {
  AppLockProvider({LockStore? store, PhoneAuth? phone, DateTime Function()? clock})
      : _store = store ?? KeystoreLockStore(),
        _phone = phone ?? PhoneAuth(),
        _now = clock ?? DateTime.now {
    WidgetsBinding.instance.addObserver(this);
  }

  static const int minPin = 4;
  static const int maxPin = 12;
  /// Wrong PINs allowed before each further one makes you wait.
  static const int freeTries = 5;

  final LockStore _store;
  final PhoneAuth _phone;
  final DateTime Function() _now;

  bool _loaded = false;
  bool _biometric = false;
  String? _pinSalt;
  String? _pinHash;
  int _lockAfterSecs = 0;
  int _wrong = 0;
  DateTime? _waitUntil;

  bool _locked = false;
  bool _covered = false;
  bool _asking = false;
  DateTime? _leftAt;

  bool get loaded => _loaded;
  bool get biometric => _biometric;
  bool get hasPin => _pinHash != null;
  bool get enabled => _biometric || hasPin;
  bool get locked => _locked;
  /// Hides the app in the app switcher.
  bool get covered => _covered && enabled;
  int get lockAfterSecs => _lockAfterSecs;

  /// How long until another PIN may be tried.
  Duration get wait {
    final left = _waitUntil?.difference(_now());
    return left == null || left.isNegative ? Duration.zero : left;
  }

  Future<bool> phoneHasBiometrics() => _phone.hasBiometrics();

  Future<void> load() async {
    try {
      final raw = await _store.read();
      if (raw != null) {
        final v = jsonDecode(raw) as Map<String, dynamic>;
        _biometric = v['biometric'] == true;
        _pinSalt = v['salt'] as String?;
        _pinHash = v['hash'] as String?;
        _lockAfterSecs = v['after'] as int? ?? 0;
        _wrong = v['wrong'] as int? ?? 0;
        _waitUntil = v['wait'] == null ? null : DateTime.fromMillisecondsSinceEpoch(v['wait'] as int);
      }
    } catch (e) {
      // The keystore that holds this also holds the sign-in, so there's nothing left to guard.
      debugPrint('Could not read the app lock: $e');
    }
    _locked = enabled;
    _loaded = true;
    notifyListeners();
  }

  Future<void> _save() async {
    if (!enabled) return _store.clear();
    await _store.write(jsonEncode({
      'biometric': _biometric,
      'salt': _pinSalt,
      'hash': _pinHash,
      'after': _lockAfterSecs,
      'wrong': _wrong,
      'wait': _waitUntil?.millisecondsSinceEpoch,
    }));
  }

  void _unlock() {
    _locked = false;
    _leftAt = null;
  }

  /// Asks for a fingerprint or face. Without a PIN, the phone's own screen lock also works, so a
  /// sensor that stops working can't lock anyone out. Null when it worked.
  Future<String?> askPhone({String reason = 'Unlock Conduit'}) async {
    if (_asking) return '';
    _asking = true;
    try {
      final problem = await _phone.ask(reason: reason, biometricOnly: hasPin);
      if (problem == null) _unlock();
      return problem;
    } finally {
      _asking = false;
      notifyListeners();
    }
  }

  /// Null when the PIN is right, otherwise what to show.
  Future<String?> tryPin(String pin) async {
    if (!hasPin) return 'No PIN is set.';
    if (wait > Duration.zero) return 'Too many wrong PINs.';
    // Counted before it's checked, so closing the app halfway doesn't give a free try.
    _wrong++;
    if (_wrong >= freeTries) {
      final secs = 30 * (1 << (_wrong - freeTries).clamp(0, 5));
      _waitUntil = _now().add(Duration(seconds: secs.clamp(30, 900)));
    }
    await _save();
    final hash = await compute(PinHash.derive, PinHash.input(pin, _pinSalt!));
    if (!PinHash.same(hash, _pinHash!)) {
      notifyListeners();
      return wait > Duration.zero ? 'Too many wrong PINs.' : 'Wrong PIN.';
    }
    _wrong = 0;
    _waitUntil = null;
    _unlock();
    await _save();
    notifyListeners();
    return null;
  }

  Future<void> setPin(String pin) async {
    final salt = PinHash.newSalt();
    final hash = await compute(PinHash.derive, PinHash.input(pin, salt));
    _pinSalt = salt;
    _pinHash = hash;
    _wrong = 0;
    _waitUntil = null;
    await _save();
    notifyListeners();
  }

  Future<void> removePin() async {
    _pinSalt = null;
    _pinHash = null;
    _wrong = 0;
    _waitUntil = null;
    await _save();
    notifyListeners();
  }

  Future<void> setBiometric(bool on) async {
    _biometric = on;
    await _save();
    notifyListeners();
  }

  Future<void> setLockAfter(int secs) async {
    _lockAfterSecs = secs;
    await _save();
    notifyListeners();
  }

  /// After signing out there's nothing left to protect.
  Future<void> reset() async {
    _biometric = false;
    _pinSalt = null;
    _pinHash = null;
    _lockAfterSecs = 0;
    _wrong = 0;
    _waitUntil = null;
    _unlock();
    await _store.clear();
    notifyListeners();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (!enabled) return;
    if (state == AppLifecycleState.resumed) {
      _covered = false;
      final left = _leftAt;
      _leftAt = null;
      if (left != null) {
        final away = _now().difference(left);
        // A clock set back counts as having been away.
        if (away.isNegative || away.inSeconds >= _lockAfterSecs) _locked = true;
      }
    } else {
      _covered = true;
      // The phone's own unlock screen also sends the app away; that isn't leaving it.
      if (state != AppLifecycleState.inactive && !_asking) _leftAt ??= _now();
    }
    notifyListeners();
  }

  /// The back button must not reach the screens behind the lock.
  @override
  Future<bool> didPopRoute() async => _locked;

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }
}
