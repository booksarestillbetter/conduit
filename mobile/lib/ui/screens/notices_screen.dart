import 'dart:async';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'package:url_launcher/url_launcher.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/notice.dart';
import '../../core/network/api_client.dart';
import '../../providers/telemetry_provider.dart';
import '../widgets/match_sheet.dart';

String _ago(DateTime t) {
  final d = DateTime.now().difference(t);
  if (d.inMinutes < 1) return 'just now';
  if (d.inHours < 1) return '${d.inMinutes} min ago';
  if (d.inDays < 1) return '${d.inHours} h ago';
  return '${d.inDays} d ago';
}

/// Everything behind the bell: what needs you, then what happened.
class NoticesScreen extends StatelessWidget {
  const NoticesScreen({super.key});

  static Future<void> open(BuildContext context) =>
      Navigator.of(context).push(MaterialPageRoute(builder: (_) => const NoticesScreen()));

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Notifications')),
      body: const NoticesView(history: true, markRead: true),
    );
  }
}

/// The open problems (and, with [history], what happened). Reloads every 15 seconds while shown.
class NoticesView extends StatefulWidget {
  final bool history;
  final bool markRead;

  /// Only problems for this zone (and ones for no zone).
  final String? zone;

  /// Leave out apps and fetchers that are down (the Pipeline's view).
  final bool downloadsOnly;

  const NoticesView({super.key, this.history = false, this.markRead = false, this.zone, this.downloadsOnly = false});

  @override
  State<NoticesView> createState() => _NoticesViewState();
}

class _NoticesViewState extends State<NoticesView> {
  NoticeList? _data;
  String? _error;
  Timer? _timer;
  bool _marked = false;

  @override
  void initState() {
    super.initState();
    _load();
    _timer = Timer.periodic(const Duration(seconds: 15), (_) => _load());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  Future<void> _load() async {
    try {
      final data = await ApiClient.getNotices();
      if (!mounted) return;
      setState(() {
        _data = data;
        _error = null;
      });
      if (widget.markRead && !_marked && (data.unread > 0 || data.history.any((h) => !h.read))) {
        _marked = true;
        await ApiClient.markNoticesRead();
      }
      if (mounted) unawaited(context.read<TelemetryProvider>().refresh());
    } catch (e) {
      if (mounted) setState(() => _error = e.toString().replaceFirst('Exception: ', ''));
    }
  }

  @override
  Widget build(BuildContext context) {
    final canFix = context.select<TelemetryProvider, bool>((t) => t.overview?.attention?.canFix ?? false);
    final data = _data;
    final open = (data?.open ?? const <Notice>[])
        .where((n) => !widget.downloadsOnly || n.kind != 'service')
        .where((n) => widget.zone == null || n.zoneId == null || n.zoneId == widget.zone)
        .toList();
    return RefreshIndicator(
      color: ConduitColors.brandLight,
      backgroundColor: ConduitColors.surface,
      onRefresh: _load,
      child: ListView(
        padding: const EdgeInsets.fromLTRB(16, 12, 16, 32),
        children: [
          if (data == null && _error == null)
            const Padding(padding: EdgeInsets.all(48), child: Center(child: CircularProgressIndicator(color: ConduitColors.brandLight))),
          if (_error != null) _note(Icons.cloud_off_outlined, ConduitColors.error, _error!),
          if (data != null) ...[
            _heading(open.isEmpty ? 'Needs attention' : 'Needs attention (${open.length})'),
            if (open.isEmpty) _note(Icons.check_circle_outline, ConduitColors.success, 'Nothing needs you right now.'),
            ...open.map((n) => NoticeCard(notice: n, canFix: canFix, onChanged: _load)),
            if (widget.history) ...[
              const SizedBox(height: 16),
              _heading('History'),
              if (data.history.isEmpty) _note(Icons.history, ConduitColors.textMuted, 'Nothing yet.'),
              ...data.history.map(_historyRow),
            ],
          ],
        ],
      ),
    );
  }

  Widget _heading(String text) => Padding(
        padding: const EdgeInsets.only(bottom: 8),
        child: Text(text.toUpperCase(),
            style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 11, fontWeight: FontWeight.w700, letterSpacing: 0.8)),
      );

  Widget _note(IconData icon, Color color, String text) => Padding(
        padding: const EdgeInsets.symmetric(vertical: 8),
        child: Row(children: [
          Icon(icon, size: 18, color: color),
          const SizedBox(width: 8),
          Expanded(child: Text(text, style: const TextStyle(color: ConduitColors.textPrimary, fontSize: 13))),
        ]),
      );

  Widget _historyRow(Notice n) {
    final (icon, color, note) = switch (n.status) {
      'resolved' => (Icons.check_circle_outline, ConduitColors.success, 'Resolved '),
      'dismissed' => (Icons.close, ConduitColors.textMuted, 'Dismissed '),
      _ => (Icons.info_outline, ConduitColors.brandLight, ''),
    };
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Padding(padding: const EdgeInsets.only(top: 2), child: Icon(icon, size: 15, color: color)),
        const SizedBox(width: 10),
        Expanded(
          child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
            Text(n.title, style: const TextStyle(color: ConduitColors.textPrimary, fontSize: 12, fontWeight: FontWeight.w600)),
            if (n.message.isNotEmpty) Text(n.message, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12)),
            Text('$note${_ago(n.closedAt ?? n.openedAt)}', style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
          ]),
        ),
      ]),
    );
  }
}

/// One open problem, with what can be done about it.
class NoticeCard extends StatefulWidget {
  final Notice notice;
  final bool canFix;
  final Future<void> Function() onChanged;

  const NoticeCard({super.key, required this.notice, required this.canFix, required this.onChanged});

  @override
  State<NoticeCard> createState() => _NoticeCardState();
}

class _NoticeCardState extends State<NoticeCard> {
  bool _busy = false;
  (bool, String)? _result;

  Future<void> _run(Future<String> Function() action) async {
    setState(() {
      _busy = true;
      _result = null;
    });
    try {
      final message = await action();
      if (mounted) setState(() => _result = (true, message));
    } catch (e) {
      if (mounted) setState(() => _result = (false, e.toString().replaceFirst('Exception: ', '')));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
    await widget.onChanged();
  }

  Future<void> _pick() async {
    final done = await MatchSheet.show(context, widget.notice);
    if (done != null && mounted) {
      setState(() => _result = (true, done));
      await widget.onChanged();
    }
  }

  @override
  Widget build(BuildContext context) {
    final n = widget.notice;
    final link = n.link == null ? null : Uri.tryParse(n.link!);
    return Container(
      margin: const EdgeInsets.only(bottom: 10),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: ConduitColors.warningBg,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: ConduitColors.warning.withValues(alpha: 0.35)),
      ),
      child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          const Padding(padding: EdgeInsets.only(top: 2), child: Icon(Icons.warning_amber_rounded, size: 18, color: ConduitColors.warningLight)),
          const SizedBox(width: 10),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(n.title, style: const TextStyle(color: ConduitColors.textPrimary, fontSize: 13, fontWeight: FontWeight.w700)),
              const SizedBox(height: 2),
              Text(n.message, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12)),
              const SizedBox(height: 4),
              Text([if (n.instance != null) n.instance!, _ago(n.openedAt)].join(' • '),
                  style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
            ]),
          ),
        ]),
        const SizedBox(height: 8),
        Wrap(spacing: 8, runSpacing: 6, children: [
          if (widget.canFix && n.canPick)
            _button(Icons.search, n.kind == 'file' ? 'Import as…' : 'Pick what it is', ConduitColors.brandLight, _busy ? null : _pick),
          if (widget.canFix && n.kind == 'import')
            _button(Icons.inventory_2_outlined, 'Try importing again', ConduitColors.successLight,
                _busy ? null : () => _run(() => ApiClient.retryNoticeImport(n.id))),
          if (link != null && (link.scheme == 'http' || link.scheme == 'https'))
            _button(Icons.open_in_new, 'Open its queue', ConduitColors.brandLight,
                () => launchUrl(link, mode: LaunchMode.externalApplication)),
          _button(Icons.close, 'Dismiss', ConduitColors.textSecondary, _busy ? null : () => _run(() => ApiClient.dismissNotice(n.id))),
        ]),
        if (_busy) const Padding(padding: EdgeInsets.only(top: 8), child: LinearProgressIndicator(minHeight: 2)),
        if (_result != null)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Text(_result!.$2, style: TextStyle(color: _result!.$1 ? ConduitColors.successLight : ConduitColors.errorLight, fontSize: 12)),
          ),
      ]),
    );
  }

  Widget _button(IconData icon, String label, Color color, VoidCallback? onTap) => OutlinedButton.icon(
        onPressed: onTap,
        icon: Icon(icon, size: 15, color: color),
        label: Text(label, style: TextStyle(color: color, fontSize: 12)),
        style: OutlinedButton.styleFrom(
          visualDensity: VisualDensity.compact,
          side: BorderSide(color: color.withValues(alpha: 0.4)),
          padding: const EdgeInsets.symmetric(horizontal: 10),
        ),
      );
}
