/// Something behind the bell: a problem that needs a person, or an entry in its history.
class Notice {
  final int id;

  /// `match`, `import`, `stage`, `visible`, `held`, `queue`, `file`, `watch`, `service` or `info`.
  final String kind;

  /// `open`, `resolved`, `dismissed` or `info`.
  final String status;
  final String title;
  final String message;
  final String? app;
  final String? zoneId;

  /// "Radarr 4K", when it's about one instance.
  final String? instance;

  /// The instance's queue page, for problems that have to be settled there.
  final String? link;
  final DateTime openedAt;
  final DateTime? closedAt;
  final bool read;

  const Notice({
    required this.id,
    required this.kind,
    required this.status,
    required this.title,
    required this.message,
    this.app,
    this.zoneId,
    this.instance,
    this.link,
    required this.openedAt,
    this.closedAt,
    this.read = false,
  });

  factory Notice.fromJson(Map<String, dynamic> j) => Notice(
        id: (j['id'] as num?)?.toInt() ?? 0,
        kind: j['kind']?.toString() ?? 'info',
        status: j['status']?.toString() ?? 'open',
        title: j['title']?.toString() ?? '',
        message: j['message']?.toString() ?? '',
        app: j['app']?.toString(),
        zoneId: j['zone_id']?.toString(),
        instance: j['instance']?.toString(),
        link: j['link']?.toString(),
        openedAt: DateTime.tryParse(j['opened_at']?.toString() ?? '')?.toLocal() ?? DateTime.now(),
        closedAt: DateTime.tryParse(j['closed_at']?.toString() ?? '')?.toLocal(),
        read: j['read'] == true,
      );

  /// Whether someone can say what it is from the app: a download or file for Radarr or Sonarr.
  bool get canPick => const ['match', 'import', 'file'].contains(kind) && (app == 'radarr' || app == 'sonarr');
}

class NoticeList {
  final List<Notice> open;
  final List<Notice> history;
  final int unread;

  const NoticeList({this.open = const [], this.history = const [], this.unread = 0});

  factory NoticeList.fromJson(Map<String, dynamic> j) {
    List<Notice> list(String k) => (j[k] is List) ? (j[k] as List).whereType<Map<String, dynamic>>().map(Notice.fromJson).toList() : <Notice>[];
    return NoticeList(open: list('open'), history: list('history'), unread: (j['unread'] as num?)?.toInt() ?? 0);
  }
}

/// A movie or show already in an Arr app's library.
class LibraryItem {
  final int id;
  final String title;
  final int? year;

  const LibraryItem({required this.id, required this.title, this.year});

  factory LibraryItem.fromJson(Map<String, dynamic> j) =>
      LibraryItem(id: (j['id'] as num?)?.toInt() ?? 0, title: j['title']?.toString() ?? '', year: (j['year'] as num?)?.toInt());
}

/// A title an Arr app could add (TMDB id for a movie, TVDB id for a show).
class CatalogItem {
  final int catalogId;
  final String title;
  final int? year;
  final String? overview;
  final String? posterUrl;

  const CatalogItem({required this.catalogId, required this.title, this.year, this.overview, this.posterUrl});

  factory CatalogItem.fromJson(Map<String, dynamic> j) => CatalogItem(
        catalogId: (j['catalog_id'] as num?)?.toInt() ?? 0,
        title: j['title']?.toString() ?? '',
        year: (j['year'] as num?)?.toInt(),
        overview: j['overview']?.toString(),
        posterUrl: j['poster_url']?.toString(),
      );
}

class QualityProfile {
  final int id;
  final String name;
  const QualityProfile(this.id, this.name);
}

/// Titles that could be added, and what to add them with.
class Catalog {
  final List<CatalogItem> items;
  final List<QualityProfile> profiles;
  final List<String> rootFolders;
  final int? defaultProfile;
  final String? defaultRoot;

  const Catalog({this.items = const [], this.profiles = const [], this.rootFolders = const [], this.defaultProfile, this.defaultRoot});

  factory Catalog.fromJson(Map<String, dynamic> j) => Catalog(
        items: (j['items'] is List) ? (j['items'] as List).whereType<Map<String, dynamic>>().map(CatalogItem.fromJson).toList() : const [],
        profiles: (j['profiles'] is List)
            ? (j['profiles'] as List).whereType<Map<String, dynamic>>().map((p) => QualityProfile((p['id'] as num?)?.toInt() ?? 0, p['name']?.toString() ?? '')).toList()
            : const [],
        rootFolders: (j['root_folders'] is List) ? (j['root_folders'] as List).map((r) => r.toString()).toList() : const [],
        defaultProfile: (j['default_profile'] as num?)?.toInt(),
        defaultRoot: j['default_root']?.toString(),
      );
}

/// An Arr instance Conduit downloads for, that a download can be sent to.
class PickTarget {
  final String app;
  final String? zoneId;
  final String name;
  const PickTarget(this.app, this.zoneId, this.name);
}
