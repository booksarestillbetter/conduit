import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../providers/telemetry_provider.dart';

class TurtleModeButton extends StatelessWidget {
  const TurtleModeButton({super.key});

  @override
  Widget build(BuildContext context) {
    final telemetry = context.watch<TelemetryProvider>();
    final isTurtle = telemetry.turtleMode;

    return IconButton(
      tooltip: isTurtle ? 'Turtle mode is on: tap to turn it off' : 'Turn on turtle mode',
      onPressed: () async {
        final messenger = ScaffoldMessenger.of(context);
        final next = !isTurtle;
        final ok = await context.read<TelemetryProvider>().setTurtleMode(next);
        messenger.showSnackBar(SnackBar(
          content: Text(!ok
              ? 'Couldn\'t change turtle mode. Check that you\'re allowed to control torrents.'
              : next
                  ? 'Turtle mode on: every fetcher uses its slower speed limits.'
                  : 'Turtle mode off: normal speeds.'),
        ));
      },
      icon: Container(
        padding: const EdgeInsets.all(6),
        decoration: BoxDecoration(
          color: isTurtle ? ConduitColors.warningBg : ConduitColors.surface,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(
            color: isTurtle ? ConduitColors.warning : ConduitColors.border,
            width: 1,
          ),
        ),
        child: Text(
          '🐢',
          style: TextStyle(
            fontSize: 16,
            shadows: isTurtle
                ? [
                    Shadow(
                      color: ConduitColors.warning.withValues(alpha: 0.8),
                      blurRadius: 8,
                    )
                  ]
                : null,
          ),
        ),
      ),
    );
  }
}
