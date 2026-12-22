import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../providers/telemetry_provider.dart';
import '../screens/notices_screen.dart';

/// The bell in the top bar: how many things need you, and a tap opens them. Hidden for
/// accounts that can't see notifications.
class NoticeBell extends StatelessWidget {
  const NoticeBell({super.key});

  @override
  Widget build(BuildContext context) {
    final attention = context.select<TelemetryProvider, ({int open, int unread})?>((t) {
      final a = t.overview?.attention;
      return a == null ? null : (open: a.open, unread: a.unread);
    });
    if (attention == null) return const SizedBox.shrink();
    final count = attention.open;
    return IconButton(
      tooltip: count > 0 ? '$count need attention' : 'Notifications',
      onPressed: () => NoticesScreen.open(context),
      icon: Badge(
        isLabelVisible: count > 0,
        backgroundColor: ConduitColors.warning,
        textColor: ConduitColors.background,
        label: Text(count > 99 ? '99+' : '$count', style: const TextStyle(fontWeight: FontWeight.bold)),
        child: Icon(
          attention.unread > 0 ? Icons.notifications_active : (count > 0 ? Icons.notifications : Icons.notifications_none),
          color: count > 0 ? ConduitColors.warningLight : ConduitColors.textSecondary,
        ),
      ),
    );
  }
}
