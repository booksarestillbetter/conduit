/// The bell's count. The server leaves it out for accounts that can't see the bell.
class OverviewAttention {
  final int open;
  final int unread;

  /// Whether this account may pick what a download is, add titles and retry imports.
  final bool canFix;

  const OverviewAttention({this.open = 0, this.unread = 0, this.canFix = false});

  factory OverviewAttention.fromJson(Map<String, dynamic> j) => OverviewAttention(
        open: (j['open'] as num?)?.toInt() ?? 0,
        unread: (j['unread'] as num?)?.toInt() ?? 0,
        canFix: j['can_fix'] == true,
      );
}

/// The server's small health snapshot (`GET /api/system/overview`).
class OverviewCounts {
  final int total, downloading, seeding, active, idle, queued, checking, paused, errors;

  const OverviewCounts({
    this.total = 0,
    this.downloading = 0,
    this.seeding = 0,
    this.active = 0,
    this.idle = 0,
    this.queued = 0,
    this.checking = 0,
    this.paused = 0,
    this.errors = 0,
  });

  factory OverviewCounts.fromJson(Map<String, dynamic> j) {
    int n(String k) => (j[k] as num?)?.toInt() ?? 0;
    return OverviewCounts(
      total: n('total'),
      downloading: n('downloading'),
      seeding: n('seeding'),
      active: n('active'),
      idle: n('idle'),
      queued: n('queued'),
      checking: n('checking'),
      paused: n('paused'),
      errors: n('errors'),
    );
  }
}

class OverviewNode {
  final String name;
  final String clientType;
  final bool connected;
  final int latencyMs;
  final int freeSpaceBytes;
  final bool lowSpace;
  final int torrents;
  final int errors;
  final int rateDownload;
  final int rateUpload;
  final bool altSpeedEnabled;

  const OverviewNode({
    required this.name,
    required this.clientType,
    required this.connected,
    required this.latencyMs,
    required this.freeSpaceBytes,
    required this.lowSpace,
    required this.torrents,
    required this.errors,
    required this.rateDownload,
    required this.rateUpload,
    required this.altSpeedEnabled,
  });

  factory OverviewNode.fromJson(Map<String, dynamic> j) => OverviewNode(
        name: j['name']?.toString() ?? '',
        clientType: j['client_type']?.toString() ?? '',
        connected: j['connected'] == true,
        latencyMs: (j['latency_ms'] as num?)?.toInt() ?? 0,
        freeSpaceBytes: (j['free_space_bytes'] as num?)?.toInt() ?? 0,
        lowSpace: j['low_space'] == true,
        torrents: (j['torrents'] as num?)?.toInt() ?? 0,
        errors: (j['errors'] as num?)?.toInt() ?? 0,
        rateDownload: (j['rate_download'] as num?)?.toInt() ?? 0,
        rateUpload: (j['rate_upload'] as num?)?.toInt() ?? 0,
        altSpeedEnabled: j['alt_speed_enabled'] == true,
      );
}

class OverviewBreaker {
  final String host;
  final String state;
  final int totalTorrents;
  final int errorTorrents;

  const OverviewBreaker({required this.host, required this.state, required this.totalTorrents, required this.errorTorrents});

  factory OverviewBreaker.fromJson(Map<String, dynamic> j) => OverviewBreaker(
        host: j['host']?.toString() ?? '',
        state: j['state']?.toString() ?? 'tripped',
        totalTorrents: (j['total_torrents'] as num?)?.toInt() ?? 0,
        errorTorrents: (j['error_torrents'] as num?)?.toInt() ?? 0,
      );

  /// Plain words for the breaker state.
  String get stateLabel => switch (state) {
        'half_open_canary' => 'Testing',
        'recovering' => 'Recovering',
        _ => 'Paused',
      };
}

class OverviewEngine {
  final String name;
  final String state;
  final String? lastError;

  const OverviewEngine({required this.name, required this.state, this.lastError});

  factory OverviewEngine.fromJson(Map<String, dynamic> j) => OverviewEngine(
        name: j['name']?.toString() ?? '',
        state: j['state']?.toString() ?? '',
        lastError: j['last_error']?.toString(),
      );
}

class PlatformOverview {
  final String overallStatus;
  final OverviewCounts counts;
  final int downloadSpeed;
  final int uploadSpeed;
  final int totalSizeBytes;
  final bool altSpeedEnabled;
  final int minFreeSpaceBytes;
  final List<OverviewNode> nodes;
  final int totalTrackers;
  final List<OverviewBreaker> circuitBreakers;
  final int enginesTotal;
  final List<OverviewEngine> engineProblems;
  final OverviewAttention? attention;

  const PlatformOverview({
    this.overallStatus = 'unknown',
    this.counts = const OverviewCounts(),
    this.downloadSpeed = 0,
    this.uploadSpeed = 0,
    this.totalSizeBytes = 0,
    this.altSpeedEnabled = false,
    this.minFreeSpaceBytes = 0,
    this.nodes = const [],
    this.totalTrackers = 0,
    this.circuitBreakers = const [],
    this.enginesTotal = 0,
    this.engineProblems = const [],
    this.attention,
  });

  int get onlineNodes => nodes.where((n) => n.connected).length;

  factory PlatformOverview.fromJson(Map<String, dynamic> j) {
    List<T> list<T>(String k, T Function(Map<String, dynamic>) f) =>
        (j[k] is List) ? (j[k] as List).whereType<Map<String, dynamic>>().map(f).toList() : <T>[];
    return PlatformOverview(
      overallStatus: j['overall_status']?.toString() ?? 'unknown',
      counts: j['counts'] is Map<String, dynamic> ? OverviewCounts.fromJson(j['counts']) : const OverviewCounts(),
      downloadSpeed: (j['total_download_speed'] as num?)?.toInt() ?? 0,
      uploadSpeed: (j['total_upload_speed'] as num?)?.toInt() ?? 0,
      totalSizeBytes: (j['total_size_bytes'] as num?)?.toInt() ?? 0,
      altSpeedEnabled: j['alt_speed_enabled'] == true,
      minFreeSpaceBytes: (j['min_free_space_bytes'] as num?)?.toInt() ?? 0,
      nodes: list('nodes', OverviewNode.fromJson),
      totalTrackers: (j['total_trackers'] as num?)?.toInt() ?? 0,
      circuitBreakers: list('circuit_breakers', OverviewBreaker.fromJson),
      enginesTotal: (j['engines_total'] as num?)?.toInt() ?? 0,
      engineProblems: list('engine_problems', OverviewEngine.fromJson),
      attention: j['attention'] is Map<String, dynamic> ? OverviewAttention.fromJson(j['attention']) : null,
    );
  }
}
