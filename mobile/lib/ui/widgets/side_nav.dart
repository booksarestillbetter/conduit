import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/overview.dart';
import '../../core/utils/formatters.dart';
import '../../providers/telemetry_provider.dart';
import '../../providers/torrents_provider.dart';
import '../layout/adaptive.dart';

class NavDestination {
  final IconData icon;
  final IconData activeIcon;
  final String label;
  const NavDestination(this.icon, this.activeIcon, this.label);
}

/// The sidebar on tablets and other wide screens: the pages, and with room to spare the current
/// speeds and every fetcher (tap one to see its torrents).
class SideNav extends StatelessWidget {
  final List<NavDestination> destinations;
  final int selected;
  final ValueChanged<int> onSelect;
  final ValueChanged<String> onOpenFetcher;
  final bool open;

  /// Null when there's no room to open it.
  final VoidCallback? onToggle;

  const SideNav({
    super.key,
    required this.destinations,
    required this.selected,
    required this.onSelect,
    required this.onOpenFetcher,
    required this.open,
    this.onToggle,
  });

  @override
  Widget build(BuildContext context) {
    final o = context.select<TelemetryProvider, PlatformOverview?>((t) => t.overview);
    final attention = o?.attention?.open ?? 0;
    final node = context.select<TorrentsProvider, String>((t) => t.selectedNode);

    return Material(
      color: ConduitColors.surface,
      child: Container(
        width: open ? 232 : 76,
        decoration: const BoxDecoration(border: Border(right: BorderSide(color: ConduitColors.border))),
        child: SafeArea(
          right: false,
          child: ListView(
            padding: EdgeInsets.symmetric(horizontal: open ? 12 : 8, vertical: 8),
            children: [
              SizedBox(
                height: 48,
                child: Row(
                  mainAxisAlignment: open ? MainAxisAlignment.start : MainAxisAlignment.center,
                  children: [
                    if (open) ...[
                      const SizedBox(width: 6),
                      const Text('🐕', style: TextStyle(fontSize: 20)),
                      const SizedBox(width: 8),
                      const Expanded(
                        child: Text('Conduit',
                            style: TextStyle(
                                fontSize: 18, fontWeight: FontWeight.w800, color: ConduitColors.brandLight, letterSpacing: -0.5)),
                      ),
                    ] else if (onToggle == null)
                      const Text('🐕', style: TextStyle(fontSize: 22)),
                    if (onToggle != null)
                      IconButton(
                        tooltip: open ? 'Make the sidebar smaller' : 'Open the sidebar',
                        icon: Icon(open ? Icons.menu_open : Icons.menu, size: 20, color: ConduitColors.textSecondary),
                        onPressed: onToggle,
                      ),
                  ],
                ),
              ),
              const SizedBox(height: 8),
              for (final (i, d) in destinations.indexed)
                _item(d, i == selected, d.label == 'Pipeline' ? attention : 0, () => onSelect(i)),
              if (open && o != null) ...[
                const SizedBox(height: 16),
                Container(
                  padding: const EdgeInsets.all(12),
                  decoration: BoxDecoration(
                    color: ConduitColors.background,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: ConduitColors.border),
                  ),
                  child: Column(children: [
                    _speed(Icons.arrow_downward, 'Download', o.downloadSpeed, ConduitColors.download),
                    const SizedBox(height: 6),
                    _speed(Icons.arrow_upward, 'Upload', o.uploadSpeed, ConduitColors.upload),
                  ]),
                ),
                const Padding(
                  padding: EdgeInsets.fromLTRB(8, 18, 8, 6),
                  child: Text('Fetchers',
                      style: TextStyle(color: ConduitColors.textMuted, fontSize: 11, fontWeight: FontWeight.w700)),
                ),
                for (final n in o.nodes)
                  InkWell(
                    borderRadius: BorderRadius.circular(8),
                    onTap: () => onOpenFetcher(n.name),
                    child: Container(
                      constraints: const BoxConstraints(minHeight: 44),
                      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
                      decoration: BoxDecoration(
                        borderRadius: BorderRadius.circular(8),
                        color: node == n.name ? ConduitColors.card : null,
                      ),
                      child: Row(children: [
                        Icon(n.connected ? Icons.circle : Icons.cloud_off,
                            size: n.connected ? 8 : 12,
                            color: !n.connected
                                ? ConduitColors.error
                                : (n.lowSpace ? ConduitColors.warning : ConduitColors.success)),
                        const SizedBox(width: 10),
                        Expanded(
                          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                            Text(n.name, overflow: TextOverflow.ellipsis, style: const TextStyle(fontSize: 12.5)),
                            Text(n.connected ? '${Formatters.formatBytes(n.freeSpaceBytes)} free' : 'offline',
                                style: TextStyle(
                                    color: n.lowSpace ? ConduitColors.warningLight : ConduitColors.textMuted, fontSize: 10)),
                          ]),
                        ),
                        Text('${n.torrents}', style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
                      ]),
                    ),
                  ),
              ],
            ],
          ),
        ),
      ),
    );
  }

  Widget _speed(IconData icon, String label, int value, Color color) => Row(children: [
        Icon(icon, size: 14, color: color),
        const SizedBox(width: 6),
        Expanded(child: Text(label, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11))),
        AnimatedNumber(value,
            format: Formatters.formatSpeed,
            style: TextStyle(color: color, fontSize: 12, fontWeight: FontWeight.w700, fontFamily: 'monospace')),
      ]);

  Widget _item(NavDestination d, bool active, int badge, VoidCallback onTap) {
    final color = active ? ConduitColors.brandLight : ConduitColors.textSecondary;
    final icon = Badge(
      isLabelVisible: badge > 0,
      backgroundColor: ConduitColors.warning,
      textColor: ConduitColors.background,
      label: Text(badge > 99 ? '99+' : '$badge'),
      child: Icon(active ? d.activeIcon : d.icon, size: 22, color: color),
    );
    return Padding(
      padding: const EdgeInsets.only(bottom: 4),
      child: Semantics(
        selected: active,
        button: true,
        child: Material(
          color: active ? ConduitColors.brand.withValues(alpha: 0.15) : Colors.transparent,
          borderRadius: BorderRadius.circular(12),
          child: InkWell(
            borderRadius: BorderRadius.circular(12),
            onTap: onTap,
            child: open
                ? Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
                    child: Row(children: [
                      icon,
                      const SizedBox(width: 14),
                      Text(d.label,
                          style: TextStyle(color: color, fontSize: 14, fontWeight: active ? FontWeight.w700 : FontWeight.w500)),
                    ]),
                  )
                : Padding(
                    padding: const EdgeInsets.symmetric(vertical: 8),
                    child: Column(children: [
                      icon,
                      const SizedBox(height: 4),
                      Text(d.label,
                          maxLines: 1,
                          style: TextStyle(color: color, fontSize: 10.5, fontWeight: active ? FontWeight.w700 : FontWeight.w500)),
                    ]),
                  ),
          ),
        ),
      ),
    );
  }
}
