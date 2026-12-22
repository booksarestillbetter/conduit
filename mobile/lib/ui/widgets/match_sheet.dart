import 'dart:async';
import 'package:material_ui/material_ui.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/notice.dart';
import '../../core/network/api_client.dart';
import '../../core/utils/release_name.dart';
import 'poster_image.dart';

/// What was chosen: a title in the library, or one to add.
class _Choice {
  final int id;
  final String title;
  final bool isNew;
  const _Choice(this.id, this.title, this.isNew);
}

/// "What is this?": search the Arr app's library, and titles it could add, and say which one a
/// download or file is. A new title is added without a search, then used.
class MatchSheet extends StatefulWidget {
  final Notice notice;
  const MatchSheet({super.key, required this.notice});

  /// Returns what the server said when it worked, or null if closed.
  static Future<String?> show(BuildContext context, Notice notice) => showModalBottomSheet<String>(
        context: context,
        isScrollControlled: true,
        backgroundColor: ConduitColors.surface,
        shape: const RoundedRectangleBorder(borderRadius: BorderRadius.vertical(top: Radius.circular(16))),
        builder: (_) => MatchSheet(notice: notice),
      );

  @override
  State<MatchSheet> createState() => _MatchSheetState();
}

class _MatchSheetState extends State<MatchSheet> {
  late final TextEditingController _query = TextEditingController(text: searchFrom(widget.notice.title));
  late final TextEditingController _season = TextEditingController(text: seasonOf(widget.notice.title));
  late final TextEditingController _episodes = TextEditingController(text: episodesOf(widget.notice.title));
  late String _app = widget.notice.app ?? 'radarr';
  late String? _zone = widget.notice.zoneId;
  List<PickTarget> _targets = [];
  List<LibraryItem>? _hits;
  Catalog? _catalog;
  _Choice? _picked;
  int? _profile;
  String? _root;
  String? _error;
  bool _busy = false;
  Timer? _debounce;
  int _searchId = 0;

  bool get _fixed => widget.notice.kind == 'file';
  bool get _isShow => _app == 'sonarr';
  String get _appName => _isShow ? 'Sonarr' : 'Radarr';

  @override
  void initState() {
    super.initState();
    if (!_fixed) {
      ApiClient.getPickTargets().then((t) {
        if (mounted) setState(() => _targets = t);
      });
    }
    _search();
  }

  @override
  void dispose() {
    _debounce?.cancel();
    _query.dispose();
    _season.dispose();
    _episodes.dispose();
    super.dispose();
  }

  void _searchSoon() {
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 400), _search);
  }

  Future<void> _search() async {
    final id = ++_searchId;
    final q = _query.text.trim();
    setState(() {
      _hits = null;
      _catalog = null;
      _error = null;
    });
    void why(Object e) {
      if (mounted && id == _searchId) setState(() => _error = e.toString().replaceFirst('Exception: ', ''));
    }

    final inLibrary = ApiClient.searchArrLibrary(_app, _zone, q).catchError((Object e) {
      why(e);
      return <LibraryItem>[];
    });
    final canAdd = q.isEmpty
        ? Future<Catalog?>.value(null)
        : ApiClient.searchArrCatalog(_app, _zone, q).then<Catalog?>((c) => c).catchError((Object e) {
            why(e);
            return null;
          });
    final found = await inLibrary;
    if (!mounted || id != _searchId) return;
    final known = bestMatch<LibraryItem>(found, widget.notice.title, (i) => i.title, (i) => i.year);
    setState(() {
      _hits = found;
      if (known != null) _picked ??= _Choice(known.id, known.title, false);
    });
    final more = await canAdd;
    if (!mounted || id != _searchId) return;
    setState(() {
      _catalog = more ?? const Catalog();
      if (more == null) return;
      if (!more.profiles.any((p) => p.id == _profile)) _profile = more.defaultProfile;
      if (!more.rootFolders.contains(_root)) _root = more.defaultRoot;
      final guess = known == null ? bestMatch<CatalogItem>(more.items, widget.notice.title, (i) => i.title, (i) => i.year) : null;
      if (guess != null) _picked ??= _Choice(guess.catalogId, guess.title, true);
    });
  }

  Future<void> _submit() async {
    final picked = _picked;
    if (picked == null) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final message = await ApiClient.matchNotice(
        widget.notice.id,
        app: _app,
        zoneId: _zone,
        libraryId: picked.isNew ? null : picked.id,
        addCatalogId: picked.isNew ? picked.id : null,
        qualityProfileId: _profile,
        rootFolder: _root,
        season: _isShow ? int.tryParse(_season.text.trim()) : null,
        episodes: _isShow ? RegExp(r'\d+').allMatches(_episodes.text).map((m) => int.parse(m.group(0)!)).toList() : const [],
      );
      if (mounted) Navigator.of(context).pop(message);
    } catch (e) {
      if (mounted) setState(() => _error = e.toString().replaceFirst('Exception: ', ''));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final picked = _picked;
    final catalog = _catalog;
    final ready = picked != null &&
        !_busy &&
        (!picked.isNew || (_profile != null && (_root ?? '').isNotEmpty)) &&
        (!_isShow || _season.text.trim().isNotEmpty);
    final targetKey = '$_app|${_zone ?? ''}';
    return SafeArea(
      child: Padding(
        padding: EdgeInsets.only(bottom: MediaQuery.of(context).viewInsets.bottom),
        child: DraggableScrollableSheet(
          expand: false,
          initialChildSize: 0.9,
          maxChildSize: 0.95,
          builder: (context, scroll) => ListView(
            controller: scroll,
            padding: const EdgeInsets.fromLTRB(16, 16, 16, 24),
            children: [
              const Text('What is this?', style: TextStyle(color: ConduitColors.textPrimary, fontSize: 17, fontWeight: FontWeight.w800)),
              const SizedBox(height: 4),
              Text(widget.notice.title, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12)),
              const SizedBox(height: 14),
              if (!_fixed && _targets.length > 1) ...[
                DropdownButtonFormField<String>(
                  initialValue: _targets.any((t) => '${t.app}|${t.zoneId ?? ''}' == targetKey) ? targetKey : null,
                  decoration: const InputDecoration(labelText: 'Send it to', isDense: true),
                  items: _targets
                      .map((t) => DropdownMenuItem(
                          value: '${t.app}|${t.zoneId ?? ''}', child: Text('${t.name} (${t.app == 'sonarr' ? 'a show' : 'a movie'})')))
                      .toList(),
                  onChanged: (v) {
                    if (v == null) return;
                    final parts = v.split('|');
                    setState(() {
                      _app = parts[0];
                      _zone = parts[1].isEmpty ? null : parts[1];
                      _picked = null;
                    });
                    _search();
                  },
                ),
                const SizedBox(height: 12),
              ],
              TextField(
                controller: _query,
                decoration: const InputDecoration(labelText: 'Search', prefixIcon: Icon(Icons.search, size: 18), isDense: true),
                onChanged: (_) {
                  setState(() => _picked = null);
                  _searchSoon();
                },
              ),
              const SizedBox(height: 16),
              _section('In $_appName'),
              if (_hits == null) _spinner(),
              if (_hits?.isEmpty ?? false) _empty(),
              ...?_hits?.map((h) => _option(
                    title: h.title,
                    year: h.year,
                    on: picked != null && !picked.isNew && picked.id == h.id,
                    onTap: () => setState(() => _picked = _Choice(h.id, h.title, false)),
                  )),
              const SizedBox(height: 12),
              _section('Not in $_appName yet'),
              if (catalog == null) _spinner(),
              if (catalog != null && catalog.items.isEmpty) _empty(),
              ...?catalog?.items.map((h) => _option(
                    title: h.title,
                    year: h.year,
                    overview: h.overview,
                    poster: h.posterUrl,
                    on: picked != null && picked.isNew && picked.id == h.catalogId,
                    onTap: () => setState(() => _picked = _Choice(h.catalogId, h.title, true)),
                  )),
              if (picked != null && picked.isNew && catalog != null) ...[
                const SizedBox(height: 12),
                DropdownButtonFormField<int>(
                  initialValue: catalog.profiles.any((p) => p.id == _profile) ? _profile : null,
                  decoration: const InputDecoration(labelText: 'Quality profile', isDense: true),
                  items: catalog.profiles.map((p) => DropdownMenuItem(value: p.id, child: Text(p.name))).toList(),
                  onChanged: (v) => setState(() => _profile = v),
                ),
                const SizedBox(height: 12),
                DropdownButtonFormField<String>(
                  initialValue: catalog.rootFolders.contains(_root) ? _root : null,
                  isExpanded: true,
                  decoration: const InputDecoration(labelText: 'Library folder', isDense: true),
                  items: catalog.rootFolders.map((r) => DropdownMenuItem(value: r, child: Text(r, overflow: TextOverflow.ellipsis))).toList(),
                  onChanged: (v) => setState(() => _root = v),
                ),
              ],
              if (_isShow) ...[
                const SizedBox(height: 12),
                Row(children: [
                  SizedBox(
                    width: 90,
                    child: TextField(
                      controller: _season,
                      keyboardType: TextInputType.number,
                      decoration: const InputDecoration(labelText: 'Season', isDense: true),
                      onChanged: (_) => setState(() {}),
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: TextField(
                      controller: _episodes,
                      decoration: const InputDecoration(labelText: 'Episodes (empty for the whole season)', hintText: '3, 4', isDense: true),
                    ),
                  ),
                ]),
              ],
              const SizedBox(height: 12),
              Text(
                picked?.isNew ?? false
                    ? '$_appName adds ${picked!.title} without searching for it${_isShow ? ', and watches for future episodes only' : ''}.'
                    : 'If the library already has a file for it, $_appName decides whether this one replaces it, as with any download.',
                style: const TextStyle(color: ConduitColors.textMuted, fontSize: 12),
              ),
              if (_error != null) ...[
                const SizedBox(height: 8),
                Text(_error!, style: const TextStyle(color: ConduitColors.errorLight, fontSize: 12)),
              ],
              const SizedBox(height: 16),
              ElevatedButton(
                onPressed: ready ? _submit : null,
                style: ElevatedButton.styleFrom(backgroundColor: ConduitColors.brandDark, foregroundColor: Colors.white),
                child: _busy
                    ? const SizedBox(width: 18, height: 18, child: CircularProgressIndicator(strokeWidth: 2, color: Colors.white))
                    : Text(picked?.isNew ?? false ? 'Add to $_appName and use it' : (_fixed ? 'Import it' : 'Use this')),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _section(String text) => Padding(
        padding: const EdgeInsets.only(bottom: 6),
        child: Text(text, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12, fontWeight: FontWeight.w700)),
      );

  Widget _spinner() => const Padding(
        padding: EdgeInsets.symmetric(vertical: 6),
        child: Align(alignment: Alignment.centerLeft, child: SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2))),
      );

  Widget _empty() => const Padding(
        padding: EdgeInsets.symmetric(vertical: 4),
        child: Text('Nothing by that name.', style: TextStyle(color: ConduitColors.textMuted, fontSize: 12)),
      );

  Widget _option({required String title, int? year, String? overview, String? poster, required bool on, required VoidCallback onTap}) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: InkWell(
        borderRadius: BorderRadius.circular(10),
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
          decoration: BoxDecoration(
            color: on ? ConduitColors.brand.withValues(alpha: 0.15) : ConduitColors.card,
            borderRadius: BorderRadius.circular(10),
            border: Border.all(color: on ? ConduitColors.brand : ConduitColors.border),
          ),
          child: Row(crossAxisAlignment: CrossAxisAlignment.start, children: [
            if (poster != null && poster.isNotEmpty) ...[
              ClipRRect(
                borderRadius: BorderRadius.circular(4),
                child: PosterImage(poster, width: 34, height: 50, fit: BoxFit.cover,
                    errorBuilder: (_, _, _) => Container(width: 34, height: 50, color: ConduitColors.cardElevated)),
              ),
              const SizedBox(width: 10),
            ],
            Expanded(
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                Text.rich(TextSpan(children: [
                  TextSpan(text: title, style: const TextStyle(color: ConduitColors.textPrimary, fontSize: 13)),
                  if (year != null) TextSpan(text: ' ($year)', style: const TextStyle(color: ConduitColors.textMuted, fontSize: 13)),
                ])),
                if (overview != null && overview.isNotEmpty)
                  Text(overview, maxLines: 2, overflow: TextOverflow.ellipsis, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11)),
              ]),
            ),
            if (on) const Icon(Icons.check_circle, size: 18, color: ConduitColors.brandLight),
          ]),
        ),
      ),
    );
  }
}
