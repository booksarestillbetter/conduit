import 'package:conduit_mobile/core/security/pin_hash.dart';
import 'package:conduit_mobile/providers/app_lock_provider.dart';
import 'package:conduit_mobile/providers/auth_provider.dart';
import 'package:conduit_mobile/ui/screens/lock_screen.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';

class MemoryStore implements LockStore {
  String? value;
  @override
  Future<String?> read() async => value;
  @override
  Future<void> write(String v) async => value = v;
  @override
  Future<void> clear() async => value = null;
}

class FakePhone extends PhoneAuth {
  String? answer;
  bool? biometricOnly;
  int asked = 0;
  @override
  Future<bool> hasBiometrics() async => true;
  @override
  Future<String?> ask({required String reason, required bool biometricOnly}) async {
    asked++;
    this.biometricOnly = biometricOnly;
    return answer;
  }
}

class SignedIn extends AuthProvider {
  @override
  bool get isAuthenticated => true;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late MemoryStore store;
  late FakePhone phone;
  late DateTime now;
  AppLockProvider make() => AppLockProvider(store: store, phone: phone, clock: () => now);
  void leave(AppLockProvider l) => l.didChangeAppLifecycleState(AppLifecycleState.paused);
  void back(AppLockProvider l) => l.didChangeAppLifecycleState(AppLifecycleState.resumed);

  setUp(() {
    store = MemoryStore();
    phone = FakePhone();
    now = DateTime(2026, 1, 1, 12);
  });

  test('PINs are hashed like the standard says', () {
    // PBKDF2-HMAC-SHA256, password "password", salt "salt", 2 rounds: the value Python's hashlib.pbkdf2_hmac gives.
    expect(PinHash.derive((pin: 'password', salt: 'c2FsdA==', rounds: 2)), 'rk0Mla9rRtMtCt/5KPBt0CowP47zwlHf1uLYWpVHTEM=');
  });

  test('off until something is set, and locked at the next start', () async {
    final lock = make();
    await lock.load();
    expect(lock.enabled || lock.locked, isFalse);
    leave(lock);
    back(lock);
    expect(lock.locked, isFalse);
    await lock.setPin('4821');
    expect(lock.locked, isFalse, reason: 'the person who set it is still here');
    expect(store.value, isNot(contains('4821')));

    final next = make();
    await next.load();
    expect(next.locked, isTrue);
    expect(await next.tryPin('1111'), 'Wrong PIN.');
    expect(next.locked, isTrue);
    expect(await next.tryPin('4821'), isNull);
    expect(next.locked, isFalse);
  });

  test('wrong PINs mean waiting, also after a restart', () async {
    final lock = make();
    await lock.load();
    await lock.setPin('4821');
    for (var i = 0; i < AppLockProvider.freeTries; i++) {
      await lock.tryPin('0000');
    }
    final next = make();
    await next.load();
    expect(next.wait.inSeconds, 30);
    expect(await next.tryPin('4821'), 'Too many wrong PINs.', reason: 'even the right one has to wait');
    now = now.add(const Duration(seconds: 31));
    await next.tryPin('0000');
    expect(next.wait.inSeconds, 60);
    now = now.add(const Duration(seconds: 61));
    expect(await next.tryPin('4821'), isNull);
  });

  test('it locks after the chosen time away', () async {
    final lock = make();
    await lock.load();
    await lock.setPin('4821');
    await lock.setLockAfter(60);
    leave(lock);
    expect(lock.covered, isTrue);
    now = now.add(const Duration(seconds: 30));
    back(lock);
    expect(lock.locked || lock.covered, isFalse);
    leave(lock);
    now = now.add(const Duration(seconds: 60));
    back(lock);
    expect(lock.locked, isTrue);
    expect(await lock.didPopRoute(), isTrue, reason: 'back must not reach the app');
  });

  test('without a PIN the phone may use its own screen lock', () async {
    final lock = make();
    await lock.load();
    await lock.setBiometric(true);
    expect(await lock.askPhone(), isNull);
    expect(phone.biometricOnly, isFalse);
    await lock.setPin('4821');
    await lock.askPhone();
    expect(phone.biometricOnly, isTrue);
    await lock.reset();
    expect(lock.enabled, isFalse);
    expect(store.value, isNull);
  });

  testWidgets('the lock covers the app until it is opened', (tester) async {
    final lock = make();
    await lock.load();
    await lock.setBiometric(true);
    phone.answer = '';
    leave(lock);
    back(lock);
    expect(lock.locked, isTrue);
    var taps = 0;
    await tester.pumpWidget(MultiProvider(
      providers: [
        ChangeNotifierProvider<AppLockProvider>.value(value: lock),
        ChangeNotifierProvider<AuthProvider>(create: (_) => SignedIn()),
      ],
      child: MaterialApp(
        builder: (_, child) => AppLockGate(child: child!),
        home: Align(alignment: Alignment.topLeft, child: TextButton(onPressed: () => taps++, child: const Text('Behind'))),
      ),
    ));
    await tester.pump();
    expect(find.text('Conduit is locked'), findsOneWidget);
    expect(phone.asked, 1, reason: 'asks once by itself');
    await tester.tap(find.text('Behind'), warnIfMissed: false);
    expect(taps, 0);
    phone.answer = null;
    await tester.tap(find.text('Unlock'));
    await tester.pump();
    await tester.pump();
    expect(find.text('Conduit is locked'), findsNothing);
    await tester.tap(find.text('Behind'));
    expect(taps, 1);
    await tester.pumpWidget(const SizedBox());
  });
}
