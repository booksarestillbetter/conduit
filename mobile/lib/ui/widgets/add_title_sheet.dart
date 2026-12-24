import 'package:material_ui/material_ui.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/notice.dart';
import '../../core/models/search_result.dart';
import '../../core/network/api_client.dart';
import 'poster_image.dart';

const _episodeChoices = [
  ('future', 'Future episodes only', 'Episodes are grabbed as they air. Nothing older is downloaded.'),
  ('latest_season', 'The latest season', 'Only its latest season, and new episodes as they air.'),
  ('first_season', 'The first season', 'Only its first season, to try it out.'),
  ('all', 'Every episode', 'Searching looks for every season at once, which can be a lot of downloads.'),
];

/// Adds a movie to Radarr or a show to Sonarr, from search.
class AddTitleSheet extends StatefulWidget {
  final ArrLookupResult item;

  /// Where it can go. Asked from the server unless given.
  final Future<List<AddTarget>>? targets;
  const AddTitleSheet({super.key, required this.item, this.targets});

  /// Returns what the server said when it was added, or null if closed.
  static Future<String?> show(BuildContext context, ArrLookupResult item) => showModalBottomSheet<String>(
        context: context,
        isScrollControlled: true,
        useSafeArea: true,
        backgroundColor: ConduitColors.surface,
        shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(16))),
        builder: (_) => AddTitleSheet(item: item),
      );

  @override
  State<AddTitleSheet> createState() => _AddTitleSheetState();
}

class _AddTitleSheetState extends State<AddTitleSheet> {
  List<AddTarget>? _targets;
  AddTarget? _target;
  int? _profile;
  String? _root;
  String _episodes = 'future';
  String? _error;
  bool _busy = false;

  bool get _isShow => widget.item.source == 'sonarr';

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final list = await (widget.targets ?? ApiClient.getAddTargets(widget.item.source, widget.item.catalogId ?? 0));
      if (!mounted) return;
      setState(() {
        _targets = list;
        _choose(list.where((t) => t.usable).firstOrNull);
      });
    } catch (e) {
      if (mounted) {
        setState(() {
          _targets = [];
          _error = e.toString().replaceFirst('Exception: ', '');
        });
      }
    }
  }

  void _choose(AddTarget? t) {
    _target = t;
    _profile = t?.defaultProfile;
    _root = t?.defaultRoot;
  }

  Future<void> _submit(bool search) async {
    final target = _target;
    if (target == null) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final message = await ApiClient.addTitle(
        app: widget.item.source,
        zoneId: target.zoneId,
        catalogId: widget.item.catalogId ?? 0,
        qualityProfileId: _profile ?? 0,
        rootFolder: _root ?? '',
        search: search,
        episodes: _isShow ? _episodes : null,
      );
      if (mounted) Navigator.of(context).pop(message);
    } catch (e) {
      if (mounted) {
        setState(() {
          _error = e.toString().replaceFirst('Exception: ', '');
          _busy = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final item = widget.item;
    final targets = _targets;
    final target = _target;
    final ready = target != null && _profile != null && (_root ?? '').isNotEmpty && !_busy;
    const gap = SizedBox(height: 14);
    Widget field<T>(String label, T? value, List<DropdownMenuItem<T>> items, void Function(T) onChanged) => DropdownButtonFormField<T>(
          key: ValueKey('$label${target?.zoneId}'),
          initialValue: value,
          isExpanded: true,
          decoration: InputDecoration(labelText: label, isDense: true),
          items: items,
          onChanged: _busy ? null : (v) => v == null ? null : setState(() => onChanged(v)),
        );
    return SingleChildScrollView(
      padding: EdgeInsets.fromLTRB(16, 20, 16, 24 + MediaQuery.paddingOf(context).bottom),
      child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(8),
            child: SizedBox(
              width: 84,
              height: 124,
              child: (item.posterUrl ?? '').isEmpty
                  ? Container(color: ConduitColors.card, child: const Icon(Icons.movie_outlined, color: ConduitColors.textMuted))
                  : PosterImage(item.posterUrl!, width: 84, height: 124, fit: BoxFit.cover, errorBuilder: (_, _, _) => Container(color: ConduitColors.card)),
            ),
          ),
          const SizedBox(width: 14),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text((item.year ?? 0) > 0 ? '${item.title} (${item.year})' : item.title,
                  style: const TextStyle(color: ConduitColors.textPrimary, fontSize: 17, fontWeight: FontWeight.w700)),
              const SizedBox(height: 6),
              Text(item.overview ?? '', maxLines: 5, overflow: TextOverflow.ellipsis, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12)),
            ]),
          ),
        ]),
        const SizedBox(height: 18),
        if (targets == null)
          const Center(child: Padding(padding: EdgeInsets.all(12), child: CircularProgressIndicator(strokeWidth: 2)))
        else ...[
          if (targets.length > 1) ...[
            field<int>(
              'Add it to',
              target == null ? null : targets.indexOf(target),
              [
                for (final (i, t) in targets.indexed)
                  DropdownMenuItem(
                    value: i,
                    enabled: t.usable,
                    child: Text(
                      t.inLibrary ? '${t.instance} (has it already)' : t.problem != null ? '${t.instance} (didn\'t answer)' : t.instance,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: t.usable ? null : ConduitColors.textMuted),
                    ),
                  ),
              ],
              (i) => _choose(targets[i]),
            ),
            gap,
          ],
          if (target != null) ...[
            field<int>('Quality profile', _profile, [for (final p in target.profiles) DropdownMenuItem(value: p.id, child: Text(p.name))], (v) => _profile = v),
            gap,
            field<String>('Library folder', _root,
                [for (final r in target.rootFolders) DropdownMenuItem(value: r, child: Text(r, overflow: TextOverflow.ellipsis))], (v) => _root = v),
            if (_isShow) ...[
              gap,
              field<String>('Episodes to get', _episodes, [for (final (v, text, _) in _episodeChoices) DropdownMenuItem(value: v, child: Text(text))],
                  (v) => _episodes = v),
              const SizedBox(height: 6),
              Text(_episodeChoices.firstWhere((c) => c.$1 == _episodes).$3, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 12)),
            ],
          ],
        ],
        for (final t in targets ?? const <AddTarget>[])
          if (t.problem != null)
            Padding(
              padding: const EdgeInsets.only(top: 10),
              child: Text('${t.instance}: ${t.problem}', style: const TextStyle(color: ConduitColors.warningLight, fontSize: 12)),
            ),
        if (_error != null)
          Padding(padding: const EdgeInsets.only(top: 10), child: Text(_error!, style: const TextStyle(color: ConduitColors.errorLight, fontSize: 12))),
        const SizedBox(height: 18),
        // Future episodes haven't aired, so there's nothing to search for.
        FilledButton(
          onPressed: ready ? () => _submit(!(_isShow && _episodes == 'future')) : null,
          style: FilledButton.styleFrom(backgroundColor: ConduitColors.brandDark, foregroundColor: Colors.white),
          child: _busy
              ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white))
              : Text(_isShow && _episodes == 'future' ? 'Add it' : 'Add and search now'),
        ),
        if (!(_isShow && _episodes == 'future')) TextButton(onPressed: ready ? () => _submit(false) : null, child: const Text('Add only')),
      ]),
    );
  }
}
