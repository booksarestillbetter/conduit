import 'package:material_ui/material_ui.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/torrent.dart';

/// What's wrong with a torrent, in the fetcher's own words. Damaged data can be repaired from here.
class TorrentErrorBanner extends StatefulWidget {
  final Torrent torrent;
  final Future<bool> Function() onVerify;

  const TorrentErrorBanner({super.key, required this.torrent, required this.onVerify});

  @override
  State<TorrentErrorBanner> createState() => _TorrentErrorBannerState();
}

class _TorrentErrorBannerState extends State<TorrentErrorBanner> {
  bool _busy = false;

  Future<void> _verify() async {
    setState(() => _busy = true);
    var ok = false;
    try {
      ok = await widget.onVerify();
    } catch (_) {}
    if (!mounted) return;
    setState(() => _busy = false);
    ScaffoldMessenger.of(context).showSnackBar(SnackBar(
      content: Text(ok ? 'Checking the data. Bad pieces are downloaded again.' : "Couldn't start the check"),
    ));
  }

  @override
  Widget build(BuildContext context) {
    final t = widget.torrent;
    if (!t.hasError) return const SizedBox.shrink();
    final message = t.errorString ?? '';
    final damaged = RegExp('piece.*corrupt', caseSensitive: false).hasMatch(message);

    return Material(
      color: ConduitColors.error.withValues(alpha: 0.12),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 10, 8, 10),
        child: Row(
          children: [
            const Icon(Icons.error_outline, color: ConduitColors.errorLight, size: 20),
            const SizedBox(width: 12),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    message.isEmpty ? 'The fetcher reports an error without saying what it is.' : message,
                    style: const TextStyle(color: ConduitColors.errorLight, fontSize: 13, fontWeight: FontWeight.w600),
                  ),
                  if (damaged)
                    const Text(
                      'Part of the download is damaged. Verifying finds every bad piece and downloads it again.',
                      style: TextStyle(color: ConduitColors.textMuted, fontSize: 12),
                    ),
                ],
              ),
            ),
            if (damaged) TextButton(onPressed: _busy ? null : _verify, child: Text(_busy ? 'Starting…' : 'Verify')),
          ],
        ),
      ),
    );
  }
}
