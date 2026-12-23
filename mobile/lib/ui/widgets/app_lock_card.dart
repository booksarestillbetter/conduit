import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../providers/app_lock_provider.dart';
import '../screens/lock_screen.dart';
import 'pin_pad.dart';

/// Settings: lock the app with a fingerprint or face, a PIN, or both.
class AppLockCard extends StatefulWidget {
  const AppLockCard({super.key});

  @override
  State<AppLockCard> createState() => _AppLockCardState();
}

class _AppLockCardState extends State<AppLockCard> {
  static const Map<int, String> _after = {0: 'Right away', 60: 'After 1 minute', 300: 'After 5 minutes', 900: 'After 15 minutes'};
  bool _phoneCan = false;

  @override
  void initState() {
    super.initState();
    context.read<AppLockProvider>().phoneHasBiometrics().then((v) {
      if (mounted) setState(() => _phoneCan = v);
    });
  }

  /// Changing the lock needs what opens it, so a phone left unlocked can't have it taken off.
  Future<bool> _confirm() async {
    if (!context.read<AppLockProvider>().enabled) return true;
    final ok = await Navigator.push<bool>(
      context,
      MaterialPageRoute(
        builder: (ctx) => Scaffold(
          appBar: AppBar(title: const Text('App lock')),
          body: SafeArea(child: UnlockView(title: "Confirm it's you", onUnlocked: () => Navigator.pop(ctx, true))),
        ),
      ),
    );
    return ok == true && mounted;
  }

  void _say(String text) => ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));

  Future<void> _setBiometric(bool on) async {
    final lock = context.read<AppLockProvider>();
    if (!await _confirm()) return;
    if (on) {
      // Has to work once before the app depends on it.
      final problem = await lock.askPhone(reason: 'Turn on unlocking with your fingerprint or face');
      if (!mounted) return;
      if (problem != null) {
        if (problem.isNotEmpty) _say(problem);
        return;
      }
    }
    await lock.setBiometric(on);
  }

  Future<void> _choosePin() async {
    final lock = context.read<AppLockProvider>();
    if (!await _confirm()) return;
    if (!mounted) return;
    final pin = await Navigator.push<String>(context, MaterialPageRoute(builder: (_) => const ChoosePinScreen()));
    if (pin == null) return;
    await lock.setPin(pin);
    if (mounted) _say('PIN saved');
  }

  Future<void> _removePin() async {
    final lock = context.read<AppLockProvider>();
    if (!await _confirm()) return;
    await lock.removePin();
    if (mounted) _say('PIN removed');
  }

  Future<void> _setAfter(int secs) async {
    final lock = context.read<AppLockProvider>();
    if (!await _confirm()) return;
    await lock.setLockAfter(secs);
  }

  @override
  Widget build(BuildContext context) {
    final lock = context.watch<AppLockProvider>();
    const title = TextStyle(fontSize: 13.5, fontWeight: FontWeight.w600);
    const sub = TextStyle(fontSize: 11, color: ConduitColors.textMuted);
    return Card(
      child: Column(
        children: [
          SwitchListTile(
            secondary: const Icon(Icons.fingerprint, color: ConduitColors.brandLight),
            title: const Text('Unlock with fingerprint or face', style: title),
            subtitle: Text(
              !_phoneCan && !lock.biometric
                  ? "Set one up in your phone's settings first"
                  : lock.hasPin
                      ? 'Your PIN works too'
                      : "Your phone's own screen lock works too",
              style: sub,
            ),
            value: lock.biometric,
            onChanged: _phoneCan || lock.biometric ? _setBiometric : null,
          ),
          ListTile(
            leading: const Icon(Icons.pin_outlined, color: ConduitColors.brandLight),
            title: Text(lock.hasPin ? 'Change PIN' : 'Set a PIN', style: title),
            subtitle: const Text('Only for this app, on this phone', style: sub),
            trailing: lock.hasPin ? TextButton(onPressed: _removePin, child: const Text('Remove')) : const Icon(Icons.chevron_right, color: ConduitColors.textMuted),
            onTap: _choosePin,
          ),
          if (lock.enabled)
            ListTile(
              leading: const Icon(Icons.timer_outlined, color: ConduitColors.brandLight),
              title: const Text('Lock after leaving the app', style: title),
              trailing: DropdownButton<int>(
                value: _after.containsKey(lock.lockAfterSecs) ? lock.lockAfterSecs : 0,
                underline: const SizedBox.shrink(),
                items: [for (final e in _after.entries) DropdownMenuItem(value: e.key, child: Text(e.value, style: const TextStyle(fontSize: 12)))],
                onChanged: (v) {
                  if (v != null && v != lock.lockAfterSecs) _setAfter(v);
                },
              ),
            ),
        ],
      ),
    );
  }
}

/// Asks for a new PIN twice.
class ChoosePinScreen extends StatefulWidget {
  const ChoosePinScreen({super.key});

  @override
  State<ChoosePinScreen> createState() => _ChoosePinScreenState();
}

class _ChoosePinScreenState extends State<ChoosePinScreen> {
  String? _first;
  String _message = '';

  Future<void> _done(String pin) async {
    if (_first == null) {
      setState(() {
        _first = pin;
        _message = '';
      });
    } else if (_first == pin) {
      Navigator.pop(context, pin);
    } else {
      setState(() {
        _first = null;
        _message = "Those didn't match. Start again.";
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Choose a PIN')),
      body: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(_first == null ? 'Type a new PIN' : 'Type it again', style: const TextStyle(fontSize: 18, fontWeight: FontWeight.bold)),
              const SizedBox(height: 8),
              Text(_message.isEmpty ? '${AppLockProvider.minPin} to ${AppLockProvider.maxPin} digits, then ✓' : _message,
                  style: TextStyle(fontSize: 13, color: _message.isEmpty ? ConduitColors.textSecondary : ConduitColors.warningLight)),
              const SizedBox(height: 20),
              PinPad(onDone: _done),
            ],
          ),
        ),
      ),
    );
  }
}
