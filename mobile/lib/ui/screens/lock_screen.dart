import 'dart:async';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../providers/app_lock_provider.dart';
import '../../providers/auth_provider.dart';
import '../widgets/pin_pad.dart';

/// Puts the lock over the whole app, dialogs and all.
class AppLockGate extends StatelessWidget {
  const AppLockGate({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final lock = context.watch<AppLockProvider>();
    final signedIn = context.select<AuthProvider, bool>((a) => a.isAuthenticated);
    if (!lock.loaded) return const _Cover();
    final locked = lock.locked && signedIn;
    final hidden = locked || (lock.covered && signedIn);
    return Stack(
      fit: StackFit.expand,
      children: [
        // Kept as it was, but out of reach: no taps, no screen reader, no keyboard focus.
        ExcludeFocus(
          excluding: hidden,
          child: ExcludeSemantics(excluding: hidden, child: AbsorbPointer(absorbing: hidden, child: child)),
        ),
        if (locked)
          const Material(color: ConduitColors.background, child: SafeArea(child: UnlockView(canSignOut: true)))
        else if (hidden)
          const _Cover(),
      ],
    );
  }
}

class _Cover extends StatelessWidget {
  const _Cover();

  @override
  Widget build(BuildContext context) =>
      const ColoredBox(color: ConduitColors.background, child: Center(child: Icon(Icons.lock_outline, size: 40, color: ConduitColors.textMuted)));
}

/// Asks for the fingerprint or face, and for the PIN if there is one.
class UnlockView extends StatefulWidget {
  const UnlockView({super.key, this.title = 'Conduit is locked', this.onUnlocked, this.canSignOut = false});
  final String title;
  final VoidCallback? onUnlocked;
  final bool canSignOut;

  @override
  State<UnlockView> createState() => _UnlockViewState();
}

class _UnlockViewState extends State<UnlockView> with WidgetsBindingObserver {
  String _message = '';
  bool _confirmSignOut = false;
  bool _askedOnce = false;
  Timer? _tick;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted && context.read<AppLockProvider>().wait > Duration.zero) setState(() {});
    });
    WidgetsBinding.instance.addPostFrameCallback((_) => _askWhenVisible());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _askWhenVisible();
  }

  /// Asks by itself once. After a cancel, the button asks again.
  void _askWhenVisible() {
    if (!mounted || _askedOnce) return;
    final state = WidgetsBinding.instance.lifecycleState;
    if (state != null && state != AppLifecycleState.resumed) return;
    if (!context.read<AppLockProvider>().biometric) return;
    _askedOnce = true;
    _askPhone();
  }

  Future<void> _askPhone() async {
    final problem = await context.read<AppLockProvider>().askPhone();
    if (!mounted) return;
    if (problem == null) {
      widget.onUnlocked?.call();
    } else {
      setState(() => _message = problem);
    }
  }

  Future<void> _tryPin(String pin) async {
    final problem = await context.read<AppLockProvider>().tryPin(pin);
    if (!mounted) return;
    if (problem == null) {
      widget.onUnlocked?.call();
    } else {
      setState(() => _message = problem);
    }
  }

  Future<void> _signOut() async {
    final lock = context.read<AppLockProvider>();
    // The sign-in goes first: if anything stops here, the lock is still on.
    await context.read<AuthProvider>().logout();
    await lock.reset();
  }

  @override
  void dispose() {
    _tick?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final lock = context.watch<AppLockProvider>();
    final wait = lock.wait;
    final waitText = 'Try again in ${wait.inSeconds >= 60 ? '${wait.inMinutes} min ${wait.inSeconds % 60} s' : '${wait.inSeconds + 1} s'}.';
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            const Icon(Icons.lock_outline, size: 36, color: ConduitColors.brandLight),
            const SizedBox(height: 12),
            Text(widget.title, textAlign: TextAlign.center, style: const TextStyle(color: ConduitColors.textPrimary, fontSize: 18, fontWeight: FontWeight.bold)),
            const SizedBox(height: 8),
            Text(
              wait > Duration.zero ? 'Too many wrong PINs. $waitText' : (_message.isEmpty && lock.hasPin ? 'Type your PIN' : _message),
              textAlign: TextAlign.center,
              style: TextStyle(color: _message.isEmpty && wait == Duration.zero ? ConduitColors.textSecondary : ConduitColors.warningLight, fontSize: 13),
            ),
            const SizedBox(height: 20),
            if (lock.hasPin) PinPad(onDone: _tryPin, enabled: wait == Duration.zero),
            if (lock.biometric) ...[
              const SizedBox(height: 12),
              ElevatedButton.icon(onPressed: _askPhone, icon: const Icon(Icons.fingerprint), label: Text(lock.hasPin ? 'Use fingerprint or face' : 'Unlock')),
            ],
            if (widget.canSignOut) ...[
              const SizedBox(height: 20),
              if (_confirmSignOut) ...[
                const Text('This signs you out and turns the lock off. You pair the app again to use it.', textAlign: TextAlign.center, style: TextStyle(color: ConduitColors.textSecondary, fontSize: 12)),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    TextButton(onPressed: () => setState(() => _confirmSignOut = false), child: const Text('Cancel')),
                    TextButton(onPressed: _signOut, child: const Text('Sign out', style: TextStyle(color: ConduitColors.errorLight))),
                  ],
                ),
              ] else
                TextButton(onPressed: () => setState(() => _confirmSignOut = true), child: const Text("Can't unlock?", style: TextStyle(color: ConduitColors.textMuted))),
            ],
          ],
        ),
      ),
    );
  }
}
