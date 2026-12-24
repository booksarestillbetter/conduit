import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/overview.dart';
import '../../core/utils/formatters.dart';
import '../../providers/telemetry_provider.dart';
import '../layout/adaptive.dart';
import '../widgets/bandwidth_chart.dart';
import '../widgets/notice_bell.dart';
import '../widgets/turtle_mode_button.dart';
import 'notices_screen.dart';
import 'nodes_screen.dart';

/// The first screen: how the whole platform is doing at a glance.
class HealthScreen extends StatelessWidget {
  /// Opens the torrent list filtered to a status (`downloading`, `seeding`, `idle`…).
  final void Function(String status) onOpenTorrents;

  const HealthScreen({super.key, required this.onOpenTorrents});

  @override
  Widget build(BuildContext context) {
    final telemetry = context.watch<TelemetryProvider>();
    final o = telemetry.overview;
    final sidebar = MediaQuery.sizeOf(context).width >= Breakpoints.sidebar;

    return Scaffold(
      appBar: AppBar(
        title: Row(
          children: [
            // The sidebar already carries the name.
            if (!sidebar) ...[const Text('🐕', style: TextStyle(fontSize: 20)), const SizedBox(width: 8)],
            Text(
              sidebar ? 'Health' : 'Conduit',
              style: TextStyle(
                fontWeight: FontWeight.w800,
                color: sidebar ? ConduitColors.textPrimary : ConduitColors.brandLight,
                letterSpacing: -0.5,
              ),
            ),
            const SizedBox(width: 8),
            _LivePill(connected: telemetry.isConnected),
          ],
        ),
        actions: const [NoticeBell(), TurtleModeButton(), SizedBox(width: 8)],
      ),
      body: RefreshIndicator(
        color: ConduitColors.brandLight,
        backgroundColor: ConduitColors.surface,
        onRefresh: telemetry.refresh,
        child: o == null
            ? ListView(children: [
                SizedBox(
                  height: 300,
                  child: Center(
                    child: telemetry.error == null
                        ? const CircularProgressIndicator(color: ConduitColors.brandLight)
                        : _Message(icon: Icons.cloud_off_outlined, text: 'Can\'t reach Conduit\n${telemetry.error}'),
                  ),
                ),
              ])
            : ListView(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 24),
                children: [
                  if (!telemetry.isConnected && telemetry.error != null)
                    _Banner(
                      color: ConduitColors.error,
                      icon: Icons.cloud_off_outlined,
                      title: 'Not updating',
                      subtitle: 'Last update ${Formatters.formatDateTime(telemetry.lastUpdate ?? DateTime.now())}. ${telemetry.error}',
                    ),
                  if (telemetry.turtleMode)
                    const _Banner(
                      color: ConduitColors.warning,
                      icon: Icons.speed,
                      title: 'Turtle mode is on',
                      subtitle: 'Every fetcher is using its slower speed limits. Tap 🐢 to turn it off.',
                    ),
                  if ((o.attention?.open ?? 0) > 0)
                    GestureDetector(
                      onTap: () => NoticesScreen.open(context),
                      child: _Banner(
                        color: ConduitColors.warning,
                        icon: Icons.notifications_active_outlined,
                        title: o.attention!.open == 1 ? '1 thing needs you' : '${o.attention!.open} things need you',
                        subtitle: 'A download no app recognises, an import that was refused, or something that\'s down. Tap to see.',
                      ),
                    ),
                  _StatusBanner(o: o),
                  const SizedBox(height: 12),
                  _CountsGrid(counts: o.counts, onTap: onOpenTorrents),
                  const SizedBox(height: 12),
                  _cards(o, telemetry),
                ],
              ),
      ),
    );
  }
}

/// One column on a phone; on a wide screen the graph gets the room and the rest sits beside it.
Widget _cards(PlatformOverview o, TelemetryProvider telemetry) => LayoutBuilder(builder: (context, box) {
      const gap = SizedBox(width: 12, height: 12);
      if (box.maxWidth < Breakpoints.twoPane - 32) {
        return Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          _BandwidthCard(o: o, telemetry: telemetry),
          gap,
          _BreakersCard(o: o),
          gap,
          _FetchersCard(o: o),
          gap,
          _EnginesCard(o: o),
        ]);
      }
      return Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Expanded(flex: 8, child: _BandwidthCard(o: o, telemetry: telemetry, chartHeight: MediaQuery.sizeOf(context).height >= 600 ? 300 : 160)),
        gap,
        Expanded(
          flex: 5,
          child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
            _FetchersCard(o: o),
            gap,
            _BreakersCard(o: o),
            gap,
            _EnginesCard(o: o),
          ]),
        ),
      ]);
    });

class _LivePill extends StatelessWidget {
  final bool connected;
  const _LivePill({required this.connected});

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
      decoration: BoxDecoration(
        color: ConduitColors.surface,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: ConduitColors.border),
      ),
      child: Row(children: [
        Container(
          width: 6,
          height: 6,
          decoration: BoxDecoration(color: connected ? ConduitColors.success : ConduitColors.error, shape: BoxShape.circle),
        ),
        const SizedBox(width: 4),
        Text(
          connected ? 'LIVE' : 'OFFLINE',
          style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 9, fontWeight: FontWeight.bold),
        ),
      ]),
    );
  }
}

class _Card extends StatelessWidget {
  final String title;
  final Widget? trailing;
  final Widget child;
  final VoidCallback? onTap;
  const _Card({required this.title, required this.child, this.trailing, this.onTap});

  @override
  Widget build(BuildContext context) {
    return Material(
      color: ConduitColors.surface,
      borderRadius: BorderRadius.circular(16),
      child: InkWell(
        borderRadius: BorderRadius.circular(16),
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.all(14),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(16),
            border: Border.all(color: ConduitColors.border),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(children: [
                Expanded(
                  child: Text(title,
                      style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12, fontWeight: FontWeight.bold)),
                ),
                ?trailing,
              ]),
              const SizedBox(height: 10),
              child,
            ],
          ),
        ),
      ),
    );
  }
}

class _Banner extends StatelessWidget {
  final Color color;
  final IconData icon;
  final String title;
  final String subtitle;
  const _Banner({required this.color, required this.icon, required this.title, required this.subtitle});

  @override
  Widget build(BuildContext context) {
    return Container(
      margin: const EdgeInsets.only(bottom: 12),
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.12),
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: color.withValues(alpha: 0.5)),
      ),
      child: Row(children: [
        Icon(icon, color: color, size: 28),
        const SizedBox(width: 12),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(title, style: TextStyle(color: color, fontSize: 16, fontWeight: FontWeight.w800)),
            const SizedBox(height: 2),
            Text(subtitle, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12)),
          ]),
        ),
      ]),
    );
  }
}

class _StatusBanner extends StatelessWidget {
  final PlatformOverview o;
  const _StatusBanner({required this.o});

  @override
  Widget build(BuildContext context) {
    final offline = o.nodes.length - o.onlineNodes;
    final lowSpace = o.nodes.where((n) => n.lowSpace).length;
    final problems = <String>[
      if (offline > 0) '$offline fetcher${offline == 1 ? '' : 's'} offline',
      if (o.circuitBreakers.isNotEmpty) '${o.circuitBreakers.length} tracker${o.circuitBreakers.length == 1 ? '' : 's'} paused',
      if (lowSpace > 0) '$lowSpace low on space',
      if (o.engineProblems.isNotEmpty) '${o.engineProblems.length} engine${o.engineProblems.length == 1 ? '' : 's'} with problems',
      if (o.counts.errors > 0) '${o.counts.errors} torrent error${o.counts.errors == 1 ? '' : 's'}',
    ];
    // The server says `degraded` when a fetcher is offline and `warning` when a tracker is
    // failing or paused.
    if (o.overallStatus == 'warning' && problems.isEmpty) problems.add('some trackers are failing announces');
    final (color, icon, title) = o.overallStatus == 'degraded' || o.engineProblems.any((e) => e.state == 'crashed')
        ? (ConduitColors.error, Icons.error, 'Needs attention')
        : problems.isEmpty
            ? (ConduitColors.success, Icons.check_circle, 'All good')
            : (ConduitColors.warning, Icons.warning_amber_rounded, 'Some problems');
    final subtitle = problems.isEmpty
        ? '${o.onlineNodes} of ${o.nodes.length} fetchers online · ${o.counts.total} torrents · ${Formatters.formatBytes(o.totalSizeBytes)}'
        : problems.join(' · ');
    return _Banner(color: color, icon: icon, title: title, subtitle: subtitle);
  }
}

class _CountsGrid extends StatelessWidget {
  final OverviewCounts counts;
  final void Function(String status) onTap;
  const _CountsGrid({required this.counts, required this.onTap});

  @override
  Widget build(BuildContext context) {
    final items = <(String, int, Color, String)>[
      ('Downloading', counts.downloading, ConduitColors.download, 'downloading'),
      ('Seeding', counts.seeding, ConduitColors.upload, 'seeding'),
      ('Active', counts.active, ConduitColors.purpleLight, 'active'),
      ('Idle', counts.idle, ConduitColors.textSecondary, 'idle'),
      ('Queued', counts.queued, ConduitColors.warningLight, 'queued'),
      ('Checking', counts.checking, ConduitColors.warningLight, 'checking'),
      ('Paused', counts.paused, ConduitColors.textSecondary, 'paused'),
      ('Errors', counts.errors, counts.errors > 0 ? ConduitColors.errorLight : ConduitColors.textSecondary, 'error'),
    ];
    return LayoutBuilder(builder: (context, box) => GridView(
      gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
        crossAxisCount: box.maxWidth >= Breakpoints.sidebar ? 8 : 4,
        mainAxisSpacing: 8,
        crossAxisSpacing: 8,
        mainAxisExtent: 76,
      ),
      shrinkWrap: true,
      physics: const NeverScrollableScrollPhysics(),
      children: [
        for (final (label, value, color, status) in items)
          Material(
            color: ConduitColors.surface,
            borderRadius: BorderRadius.circular(12),
            child: InkWell(
              borderRadius: BorderRadius.circular(12),
              onTap: () => onTap(status),
              child: Container(
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: ConduitColors.border),
                ),
                child: Column(mainAxisAlignment: MainAxisAlignment.center, children: [
                  FittedBox(
                    child: AnimatedNumber(value,
                        style: TextStyle(color: color, fontSize: 22, fontWeight: FontWeight.w800, fontFamily: 'monospace')),
                  ),
                  const SizedBox(height: 2),
                  Text(label, maxLines: 1, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 10)),
                ]),
              ),
            ),
          ),
      ],
    ));
  }
}

class _BandwidthCard extends StatelessWidget {
  final PlatformOverview o;
  final TelemetryProvider telemetry;
  final double chartHeight;
  const _BandwidthCard({required this.o, required this.telemetry, this.chartHeight = 160});

  @override
  Widget build(BuildContext context) {
    return _Card(
      title: 'Bandwidth',
      trailing: telemetry.historyLoading
          ? const SizedBox(width: 14, height: 14, child: CircularProgressIndicator(strokeWidth: 2, color: ConduitColors.brandLight))
          : null,
      child: Column(children: [
        Align(alignment: Alignment.centerLeft, child: Wrap(spacing: 6, children: [
          for (final h in TelemetryProvider.historyRanges)
            ChoiceChip(
                label: Text(h == TelemetryProvider.live ? 'Live' : (h < 24 ? '${h}h' : '${h ~/ 24}d')),
                showCheckmark: false,
                side: BorderSide(color: telemetry.historyHours == h ? ConduitColors.brand : ConduitColors.border),
                selected: telemetry.historyHours == h,
                onSelected: (_) => telemetry.setHistoryHours(h),
                visualDensity: VisualDensity.compact,
                labelStyle: TextStyle(
                  fontSize: 11,
                  color: telemetry.historyHours == h ? ConduitColors.brandLight : ConduitColors.textSecondary,
                ),
                selectedColor: ConduitColors.brand.withValues(alpha: 0.2),
                backgroundColor: ConduitColors.surface,
            ),
        ])),
        const SizedBox(height: 10),
        BandwidthChart(
          // A new range starts unzoomed.
          key: ValueKey(telemetry.historyHours),
          points: telemetry.bandwidthHistory,
          height: chartHeight,
          downloadNow: o.downloadSpeed,
          uploadNow: o.uploadSpeed,
          span: telemetry.historyHours == TelemetryProvider.live ? TelemetryProvider.liveSpan : null,
          minSpan: telemetry.historyHours == TelemetryProvider.live ? const Duration(seconds: 30) : const Duration(minutes: 5),
        ),
      ]),
    );
  }
}

class _BreakersCard extends StatelessWidget {
  final PlatformOverview o;
  const _BreakersCard({required this.o});

  @override
  Widget build(BuildContext context) {
    final open = o.circuitBreakers;
    return _Card(
      title: 'Circuit breakers',
      trailing: Text('${o.totalTrackers} trackers', style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
      child: open.isEmpty
          ? const _Line(icon: Icons.check_circle_outline, color: ConduitColors.successLight, text: 'None open. Every tracker is working.')
          : Column(children: [
              for (final b in open)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 4),
                  child: Row(children: [
                    const Icon(Icons.power_off_outlined, size: 16, color: ConduitColors.warningLight),
                    const SizedBox(width: 8),
                    Expanded(child: Text(b.host, style: const TextStyle(fontSize: 13), overflow: TextOverflow.ellipsis)),
                    Text('${b.stateLabel} · ${b.totalTorrents} torrents',
                        style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
                  ]),
                ),
            ]),
    );
  }
}

class _FetchersCard extends StatelessWidget {
  final PlatformOverview o;
  const _FetchersCard({required this.o});

  @override
  Widget build(BuildContext context) {
    return _Card(
      title: 'Fetchers and disk space',
      trailing: Row(children: [
        Text('${o.onlineNodes} of ${o.nodes.length} online', style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
        const Icon(Icons.chevron_right, size: 16, color: ConduitColors.textMuted),
      ]),
      onTap: () => Navigator.push(context, MaterialPageRoute(builder: (_) => const NodesScreen())),
      child: Column(children: [
        if (o.nodes.isEmpty) const _Line(icon: Icons.info_outline, color: ConduitColors.textMuted, text: 'No fetchers set up.'),
        for (final n in o.nodes)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 5),
            child: Row(children: [
              Container(
                width: 8,
                height: 8,
                decoration: BoxDecoration(
                  color: !n.connected ? ConduitColors.error : (n.lowSpace ? ConduitColors.warning : ConduitColors.success),
                  shape: BoxShape.circle,
                ),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                  Text(n.name, style: const TextStyle(fontSize: 13, fontWeight: FontWeight.w600), overflow: TextOverflow.ellipsis),
                  Text(
                    n.connected
                        ? '${n.clientType} · ${n.torrents} torrents · ${n.latencyMs} ms'
                        : '${n.clientType} · offline',
                    style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11),
                  ),
                ]),
              ),
              if (n.connected)
                Column(crossAxisAlignment: CrossAxisAlignment.end, children: [
                  Text(
                    '${Formatters.formatBytes(n.freeSpaceBytes)} free',
                    style: TextStyle(
                      fontSize: 12,
                      fontWeight: FontWeight.w600,
                      color: n.lowSpace ? ConduitColors.warningLight : ConduitColors.textPrimary,
                    ),
                  ),
                  Text(
                    n.lowSpace
                        ? 'below ${Formatters.formatBytes(o.minFreeSpaceBytes, decimals: 0)}, purging'
                        : '↓${Formatters.formatSpeed(n.rateDownload)} ↑${Formatters.formatSpeed(n.rateUpload)}',
                    style: const TextStyle(color: ConduitColors.textMuted, fontSize: 10, fontFamily: 'monospace'),
                  ),
                ]),
            ]),
          ),
      ]),
    );
  }
}

class _EnginesCard extends StatelessWidget {
  final PlatformOverview o;
  const _EnginesCard({required this.o});

  @override
  Widget build(BuildContext context) {
    final problems = o.engineProblems;
    return _Card(
      title: 'Conduit engines',
      child: problems.isEmpty
          ? _Line(
              icon: Icons.check_circle_outline,
              color: ConduitColors.successLight,
              text: 'All ${o.enginesTotal} running normally.',
            )
          : Column(children: [
              for (final e in problems)
                Padding(
                  padding: const EdgeInsets.symmetric(vertical: 4),
                  child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
                    Icon(e.state == 'crashed' ? Icons.error_outline : Icons.warning_amber_rounded,
                        size: 16, color: e.state == 'crashed' ? ConduitColors.errorLight : ConduitColors.warningLight),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                        Text('${e.name} (${e.state})', style: const TextStyle(fontSize: 13)),
                        if (e.lastError != null && e.lastError!.isNotEmpty)
                          Text(e.lastError!,
                              maxLines: 3,
                              overflow: TextOverflow.ellipsis,
                              style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
                      ]),
                    ),
                  ]),
                ),
            ]),
    );
  }
}

class _Line extends StatelessWidget {
  final IconData icon;
  final Color color;
  final String text;
  const _Line({required this.icon, required this.color, required this.text});

  @override
  Widget build(BuildContext context) => Row(children: [
        Icon(icon, size: 16, color: color),
        const SizedBox(width: 8),
        Expanded(child: Text(text, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12))),
      ]);
}

class _Message extends StatelessWidget {
  final IconData icon;
  final String text;
  const _Message({required this.icon, required this.text});

  @override
  Widget build(BuildContext context) => Padding(
        padding: const EdgeInsets.all(24),
        child: Column(mainAxisSize: MainAxisSize.min, children: [
          Icon(icon, size: 40, color: ConduitColors.textMuted),
          const SizedBox(height: 12),
          Text(text, textAlign: TextAlign.center, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 13)),
        ]),
      );
}
