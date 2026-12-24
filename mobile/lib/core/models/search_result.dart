import 'torrent.dart';

/// A Sonarr or Radarr lookup result from the universal search.
class ArrLookupResult {
  final String source; // sonarr | radarr
  final String nodeName;
  final bool inLibrary;
  final String title;
  final int? year;
  final String? overview;
  final String? posterUrl;
  final String? network;
  final String? status;
  /// That Sonarr/Radarr's own page: the item in the library, or its "add new" search.
  final String openUrl;
  /// What Radarr knows a movie by, and Sonarr a show.
  final int? tmdbId;
  final int? tvdbId;

  const ArrLookupResult({
    required this.source,
    required this.nodeName,
    required this.inLibrary,
    required this.title,
    required this.openUrl,
    this.year,
    this.overview,
    this.posterUrl,
    this.network,
    this.status,
    this.tmdbId,
    this.tvdbId,
  });

  /// The id to add it with, or null when it has none.
  int? get catalogId {
    final id = source == 'radarr' ? tmdbId : tvdbId;
    return (id ?? 0) > 0 ? id : null;
  }

  factory ArrLookupResult.fromJson(Map<String, dynamic> j) => ArrLookupResult(
        source: j['source']?.toString() ?? '',
        nodeName: j['node_name']?.toString() ?? '',
        inLibrary: j['in_library'] == true,
        title: j['title']?.toString() ?? '',
        year: (j['year'] as num?)?.toInt(),
        overview: j['overview']?.toString(),
        posterUrl: j['poster_url']?.toString(),
        network: j['network']?.toString(),
        status: j['status']?.toString(),
        openUrl: j['open_url']?.toString() ?? '',
        tmdbId: (j['tmdb_id'] as num?)?.toInt(),
        tvdbId: (j['tvdb_id'] as num?)?.toInt(),
      );
}

class UniversalSearchResult {
  final List<ArrLookupResult> shows;
  final List<ArrLookupResult> movies;
  final List<Torrent> torrents;
  final int pastGrabs;
  final int plays;
  final List<String> warnings;

  const UniversalSearchResult({
    this.shows = const [],
    this.movies = const [],
    this.torrents = const [],
    this.pastGrabs = 0,
    this.plays = 0,
    this.warnings = const [],
  });

  bool get isEmpty => shows.isEmpty && movies.isEmpty && torrents.isEmpty;

  factory UniversalSearchResult.fromJson(Map<String, dynamic> j) {
    List<ArrLookupResult> arr(String k) =>
        (j[k] is List) ? (j[k] as List).whereType<Map<String, dynamic>>().map(ArrLookupResult.fromJson).toList() : [];
    final history = j['history'] is Map ? j['history'] as Map : const {};
    return UniversalSearchResult(
      shows: arr('sonarr'),
      movies: arr('radarr'),
      torrents: (j['torrents'] is List)
          ? (j['torrents'] as List).whereType<Map<String, dynamic>>().map(Torrent.fromJson).toList()
          : [],
      pastGrabs: (history['grabs'] is List) ? (history['grabs'] as List).length : 0,
      plays: (history['scrobbles'] is List) ? (history['scrobbles'] as List).length : 0,
      warnings: (j['warnings'] is List) ? (j['warnings'] as List).map((e) => e.toString()).toList() : [],
    );
  }
}
