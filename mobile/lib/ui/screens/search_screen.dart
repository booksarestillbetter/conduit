import 'dart:async';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';
import '../../core/constants/app_colors.dart';
import '../../core/models/search_result.dart';
import '../../core/network/api_client.dart';
import '../widgets/poster_image.dart';
import '../widgets/torrent_card.dart';
import 'torrent_detail_screen.dart';

/// Search Sonarr, Radarr, the fetchers and history at once, like the web app's search.
/// A show or movie that isn't in the library opens Sonarr's or Radarr's own "add" page.
class SearchScreen extends StatefulWidget {
  const SearchScreen({super.key});

  @override
  State<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends State<SearchScreen> {
  final _controller = TextEditingController();
  Timer? _debounce;
  int _requestId = 0;
  bool _loading = false;
  String? _error;
  UniversalSearchResult? _result;
  String _query = '';

  @override
  void dispose() {
    _debounce?.cancel();
    _controller.dispose();
    super.dispose();
  }

  void _onChanged(String value) {
    setState(() {});
    _debounce?.cancel();
    _debounce = Timer(const Duration(milliseconds: 600), () => _search(value));
  }

  Future<void> _search(String value) async {
    final q = value.trim();
    if (q == _query && _result != null) return;
    final id = ++_requestId;
    if (q.length < 2) {
      setState(() {
        _query = q;
        _result = null;
        _error = null;
        _loading = false;
      });
      return;
    }
    setState(() {
      _query = q;
      _loading = true;
      _error = null;
    });
    try {
      final r = await ApiClient.universalSearch(q);
      if (!mounted || id != _requestId) return;
      setState(() {
        _result = r;
        _loading = false;
      });
    } catch (e) {
      if (!mounted || id != _requestId) return;
      setState(() {
        _error = e.toString().replaceAll('Exception: ', '');
        _loading = false;
      });
    }
  }

  Future<void> _open(ArrLookupResult r) async {
    final uri = Uri.tryParse(r.openUrl);
    final ok = uri != null && (uri.scheme == 'https' || uri.scheme == 'http') &&
        await launchUrl(uri, mode: LaunchMode.externalApplication);
    if (!ok && mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Couldn\'t open ${r.nodeName}. Is it reachable from this phone?')),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final r = _result;
    return Scaffold(
      appBar: AppBar(title: const Text('Search', style: TextStyle(fontWeight: FontWeight.w800))),
      body: Column(children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
          child: TextField(
            controller: _controller,
            autofocus: false,
            textInputAction: TextInputAction.search,
            decoration: InputDecoration(
              hintText: 'Shows, movies, torrents…',
              prefixIcon: const Icon(Icons.search, size: 18, color: ConduitColors.textMuted),
              suffixIcon: _controller.text.isEmpty
                  ? null
                  : IconButton(
                      icon: const Icon(Icons.clear, size: 16, color: ConduitColors.textMuted),
                      onPressed: () {
                        _controller.clear();
                        _onChanged('');
                      },
                    ),
            ),
            onChanged: _onChanged,
            onSubmitted: (v) {
              _debounce?.cancel();
              _query = '';
              _search(v);
            },
          ),
        ),
        if (_loading) const LinearProgressIndicator(minHeight: 2, color: ConduitColors.brandLight),
        Expanded(
          child: _error != null
              ? _hint(Icons.error_outline, _error!)
              : r == null
                  ? _hint(Icons.travel_explore, 'Search Sonarr, Radarr and the fetchers.\nTap a show or movie that isn\'t in your library to add it.')
                  : r.isEmpty
                      ? _hint(Icons.search_off, 'Nothing found for "$_query".')
                      : ListView(
                          padding: const EdgeInsets.only(bottom: 24),
                          children: [
                            for (final w in r.warnings)
                              Padding(
                                padding: const EdgeInsets.fromLTRB(16, 0, 16, 6),
                                child: Text(w, style: const TextStyle(color: ConduitColors.warningLight, fontSize: 11)),
                              ),
                            if (r.pastGrabs > 0 || r.plays > 0)
                              Padding(
                                padding: const EdgeInsets.fromLTRB(16, 0, 16, 6),
                                child: Text(
                                  'Seen before: ${r.pastGrabs} past grab${r.pastGrabs == 1 ? '' : 's'}, ${r.plays} Plex play${r.plays == 1 ? '' : 's'}',
                                  style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11),
                                ),
                              ),
                            if (r.shows.isNotEmpty) _section('Shows (Sonarr)'),
                            ...r.shows.map(_arrRow),
                            if (r.movies.isNotEmpty) _section('Movies (Radarr)'),
                            ...r.movies.map(_arrRow),
                            if (r.torrents.isNotEmpty) _section('On the fetchers'),
                            ...r.torrents.map((t) => TorrentCard(
                                  torrent: t,
                                  onTap: () => Navigator.push(
                                    context,
                                    MaterialPageRoute(builder: (_) => TorrentDetailScreen(compoundId: t.compoundId)),
                                  ),
                                )),
                          ],
                        ),
        ),
      ]),
    );
  }

  Widget _hint(IconData icon, String text) => Center(
        child: Padding(
          padding: const EdgeInsets.all(32),
          child: Column(mainAxisSize: MainAxisSize.min, children: [
            Icon(icon, size: 40, color: ConduitColors.textMuted),
            const SizedBox(height: 12),
            Text(text, textAlign: TextAlign.center, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 13)),
          ]),
        ),
      );

  Widget _section(String title) => Padding(
        padding: const EdgeInsets.fromLTRB(16, 14, 16, 6),
        child: Text(title, style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 12, fontWeight: FontWeight.bold)),
      );

  Widget _arrRow(ArrLookupResult r) {
    final subtitle = [
      if (r.year != null && r.year! > 0) '${r.year}',
      if (r.network != null && r.network!.isNotEmpty) r.network!,
      r.nodeName,
    ].join(' · ');
    return InkWell(
      onTap: () => _open(r),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 6),
        child: Row(children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(6),
            child: SizedBox(
              width: 44,
              height: 64,
              child: r.posterUrl == null || r.posterUrl!.isEmpty
                  ? Container(color: ConduitColors.card, child: const Icon(Icons.movie_outlined, color: ConduitColors.textMuted))
                  : PosterImage(
                      r.posterUrl!,
                      width: 44,
                      height: 64,
                      fit: BoxFit.cover,
                      errorBuilder: (_, _, _) => Container(color: ConduitColors.card),
                    ),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
              Text(r.title, style: const TextStyle(fontSize: 14, fontWeight: FontWeight.w600), maxLines: 2, overflow: TextOverflow.ellipsis),
              const SizedBox(height: 2),
              Text(subtitle, style: const TextStyle(color: ConduitColors.textMuted, fontSize: 11), overflow: TextOverflow.ellipsis),
            ]),
          ),
          const SizedBox(width: 8),
          r.inLibrary
              ? Container(
                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                  decoration: BoxDecoration(color: ConduitColors.successBg, borderRadius: BorderRadius.circular(8)),
                  child: const Text('In library', style: TextStyle(color: ConduitColors.successLight, fontSize: 11)),
                )
              : FilledButton.tonalIcon(
                  onPressed: () => _open(r),
                  icon: const Icon(Icons.add, size: 16),
                  label: const Text('Add', style: TextStyle(fontSize: 12)),
                  style: FilledButton.styleFrom(visualDensity: VisualDensity.compact),
                ),
        ]),
      ),
    );
  }
}
