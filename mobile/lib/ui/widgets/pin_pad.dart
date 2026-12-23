import 'package:material_ui/material_ui.dart';
import '../../core/constants/app_colors.dart';
import '../../providers/app_lock_provider.dart';

/// A number pad with dots for what's typed. The keyboard isn't used: it could remember the PIN,
/// and the lock covers the part of the app a keyboard field needs.
class PinPad extends StatefulWidget {
  const PinPad({super.key, required this.onDone, this.enabled = true});

  /// Called with the PIN; the pad then empties.
  final Future<void> Function(String pin) onDone;
  final bool enabled;

  @override
  State<PinPad> createState() => _PinPadState();
}

class _PinPadState extends State<PinPad> {
  String _pin = '';
  bool _busy = false;

  bool get _ready => widget.enabled && !_busy;

  Future<void> _done() async {
    final pin = _pin;
    setState(() => _busy = true);
    await widget.onDone(pin);
    if (mounted) {
      setState(() {
        _busy = false;
        _pin = '';
      });
    }
  }

  Widget _key(Widget child, String label, VoidCallback? onTap) => Semantics(
        button: true,
        label: label,
        excludeSemantics: true,
        child: SizedBox(
          width: 76,
          height: 64,
          child: TextButton(
            onPressed: onTap,
            style: TextButton.styleFrom(foregroundColor: ConduitColors.textPrimary, shape: const CircleBorder()),
            child: child,
          ),
        ),
      );

  Widget _digit(int d) => _key(
        Text('$d', style: const TextStyle(fontSize: 26)),
        '$d',
        _ready && _pin.length < AppLockProvider.maxPin ? () => setState(() => _pin += '$d') : null,
      );

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Semantics(
          label: '${_pin.length} digits typed',
          child: SizedBox(
            height: 28,
            child: _busy
                ? const SizedBox(width: 20, height: 20, child: CircularProgressIndicator(strokeWidth: 2))
                : Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (var i = 0; i < (_pin.length < AppLockProvider.minPin ? AppLockProvider.minPin : _pin.length); i++)
                        Container(
                          margin: const EdgeInsets.symmetric(horizontal: 5),
                          width: 11,
                          height: 11,
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            color: i < _pin.length ? ConduitColors.brandLight : ConduitColors.cardElevated,
                          ),
                        ),
                    ],
                  ),
          ),
        ),
        const SizedBox(height: 12),
        for (final row in const [[1, 2, 3], [4, 5, 6], [7, 8, 9]])
          Row(mainAxisSize: MainAxisSize.min, children: [for (final d in row) _digit(d)]),
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            _key(const Icon(Icons.backspace_outlined), 'Delete', _ready && _pin.isNotEmpty ? () => setState(() => _pin = _pin.substring(0, _pin.length - 1)) : null),
            _digit(0),
            _key(const Icon(Icons.check), 'OK', _ready && _pin.length >= AppLockProvider.minPin ? _done : null),
          ],
        ),
      ],
    );
  }
}
