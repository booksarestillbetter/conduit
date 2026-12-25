import 'dart:async';
import 'dart:convert';
import 'package:http/http.dart' as http;
import '../app_version.dart';
import '../this_device.dart';
import '../storage/session_manager.dart';
import 'cert_pins.dart';
import '../models/torrent.dart';
import '../models/node.dart';
import '../models/media_grab.dart';
import '../models/circuit_breaker.dart';
import '../models/peer.dart';
import '../models/overview.dart';
import '../models/search_result.dart';
import '../models/cluster_stats.dart';
import '../models/notice.dart';

class ReleaseCandidate {
  final String guid;
  final String title;
  final String? indexer;
  final int indexerId;
  final int size;
  final int seeders;
  final int leechers;
  final String? quality;
  final int ageMinutes;
  final String? protocol;
  final String? downloadUrl;

  ReleaseCandidate({
    required this.guid,
    required this.title,
    this.indexer,
    required this.indexerId,
    required this.size,
    this.seeders = 0,
    this.leechers = 0,
    this.quality,
    this.ageMinutes = 0,
    this.protocol,
    this.downloadUrl,
  });

  factory ReleaseCandidate.fromJson(Map<String, dynamic> json) {
    return ReleaseCandidate(
      guid: json['guid']?.toString() ?? '',
      title: json['title']?.toString() ?? 'Release',
      indexer: json['indexer']?.toString(),
      indexerId: (json['indexerId'] as num?)?.toInt() ?? (json['indexer_id'] as num?)?.toInt() ?? 0,
      size: (json['size'] as num?)?.toInt() ?? 0,
      seeders: (json['seeders'] as num?)?.toInt() ?? 0,
      leechers: (json['leechers'] as num?)?.toInt() ?? 0,
      quality: json['quality'] is Map ? (json['quality']['quality']?['name']?.toString() ?? json['quality']?['name']?.toString()) : json['quality']?.toString(),
      ageMinutes: (json['ageMinutes'] as num?)?.toInt() ?? (json['age_minutes'] as num?)?.toInt() ?? 0,
      protocol: json['protocol']?.toString(),
      downloadUrl: json['downloadUrl']?.toString() ?? json['download_url']?.toString(),
    );
  }
}

/// Thrown when the account has two-factor sign-in on and no (or a wrong) code was given.
class TwoFactorRequired implements Exception {
  final String message;
  TwoFactorRequired([this.message = 'Enter the 6-digit code from your authenticator app.']);
  @override
  String toString() => message;
}

/// One shared connection pool for every request. A 401 on a request that carried a session
/// token means the session ended (expired, revoked, password changed): it's reported on
/// [ApiClient.sessionExpired] so the app can return to sign-in.
class _SessionClient extends http.BaseClient {
  final http.Client _inner = http.Client();
  final StreamController<void> expired = StreamController<void>.broadcast();

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final response = await _inner.send(request);
    if (response.statusCode == 401 && request.headers.containsKey('Authorization')) {
      expired.add(null);
    }
    return response;
  }
}

class ApiClient {
  static const Duration _timeout = Duration(seconds: 10);
  static final _SessionClient _http = _SessionClient();

  /// Fires when the server rejects the saved session.
  static Stream<void> get sessionExpired => _http.expired.stream;

  static Future<Map<String, String>> _getHeaders({bool requireAuth = true}) async {
    final headers = {
      'Content-Type': 'application/json',
      'Accept': 'application/json',
      'X-Conduit-App': appVersion,
    };
    if (requireAuth) {
      final token = await SessionManager.getAuthToken();
      if (token != null && token.isNotEmpty) {
        headers['Authorization'] = 'Bearer $token';
      }
    }
    return headers;
  }

  // --- Authentication ---

  static Future<Map<String, dynamic>> pairWithQr({
    required String serverUrl,
    required String pairCode,
    String? deviceName,
  }) async {
    var baseUrl = serverUrl.trim();
    if (baseUrl.endsWith('/')) baseUrl = baseUrl.substring(0, baseUrl.length - 1);

    final uri = Uri.parse('$baseUrl/api/auth/mobile/pair');
    final device = await ThisDevice.load();
    try {
      final response = await _http.post(
        uri,
        headers: {'Content-Type': 'application/json'},
        body: jsonEncode({
          'pair_code': pairCode,
          'device_name': deviceName ?? device.name,
          'device_id': device.id,
          'platform': device.platform,
          'app_version': appVersion,
        }),
      ).timeout(_timeout, onTimeout: () {
        throw TimeoutException('Connection timed out connecting to $baseUrl. Verify server address and network connectivity.');
      });

      if (response.statusCode >= 200 && response.statusCode < 300) {
        final data = jsonDecode(response.body) as Map<String, dynamic>;
        final token = data['token'] as String;
        final user = data['user'] as Map<String, dynamic>?;
        await SessionManager.saveSession(
          serverUrl: baseUrl,
          token: token,
          username: user?['username']?.toString(),
          deviceName: deviceName,
        );
        return data;
      } else {
        try {
          final error = jsonDecode(response.body);
          throw Exception(error['error'] ?? error['message'] ?? 'Failed to pair device (${response.statusCode})');
        } catch (e) {
          if (e is Exception && !e.toString().contains('FormatException')) rethrow;
          throw Exception('Pairing failed: HTTP ${response.statusCode}');
        }
      }
    } on TimeoutException {
      rethrow;
    } catch (e) {
      // A certificate the phone doesn't trust also mentions "OS Error". Keep it as it is so the
      // caller can offer to trust the certificate instead of saying the server is unreachable.
      if (CertPins.looksLikeCertError(e)) rethrow;
      if (e.toString().contains('Failed host lookup') ||
          e.toString().contains('Connection refused') ||
          e.toString().contains('Network is unreachable') ||
          e.toString().contains('OS Error')) {
        throw Exception('Cannot reach server at $baseUrl. Check network connection or server address.');
      }
      rethrow;
    }
  }

  static Future<Map<String, dynamic>> login({
    required String serverUrl,
    required String username,
    required String password,
    String? totpCode,
  }) async {
    var baseUrl = serverUrl.trim();
    if (baseUrl.endsWith('/')) baseUrl = baseUrl.substring(0, baseUrl.length - 1);

    final uri = Uri.parse('$baseUrl/api/auth/login');
    final device = await ThisDevice.load();
    final response = await _http.post(
      uri,
      headers: {'Content-Type': 'application/json'},
      body: jsonEncode({
        'username': username,
        'password': password,
        if (totpCode != null && totpCode.isNotEmpty) 'totp_code': totpCode,
        'device': {'name': device.name, 'id': device.id, 'platform': device.platform, 'app_version': appVersion},
      }),
    ).timeout(_timeout);

    if (response.statusCode >= 200 && response.statusCode < 300) {
      final data = jsonDecode(response.body) as Map<String, dynamic>;
      // Two-step sign-in: the password was right, now the server wants the 2FA code.
      if (data['requires_2fa'] == true || data['token'] == null) {
        throw TwoFactorRequired();
      }
      final token = data['token'] as String;
      await SessionManager.saveSession(
        serverUrl: baseUrl,
        token: token,
        username: username,
      );
      return data;
    } else {
      final error = jsonDecode(response.body);
      throw Exception(error['error'] ?? error['message'] ?? 'Login failed (${response.statusCode})');
    }
  }

  /// Takes this device off the server's list, so its sign-in stops working there too. Signing out
  /// here goes ahead even when the server can't be reached.
  static Future<void> signOutOnServer() async {
    try {
      final baseUrl = await SessionManager.getServerUrl();
      if (baseUrl == null) return;
      await _http.post(Uri.parse('$baseUrl/api/auth/logout'), headers: await _getHeaders()).timeout(const Duration(seconds: 4));
    } catch (_) {}
  }

  static Future<List<Torrent>> getTorrents({String? node, String? zone}) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return [];

    final queryParams = <String, String>{};
    if (node != null && node != 'all') queryParams['node'] = node;
    if (zone != null && zone.isNotEmpty) queryParams['zone'] = zone;

    final uri = Uri.parse('$baseUrl/api/torrents').replace(queryParameters: queryParams.isNotEmpty ? queryParams : null);
    final response = await _http.get(uri, headers: await _getHeaders()).timeout(_timeout);
    if (response.statusCode == 200) {
      final data = jsonDecode(response.body);
      if (data is List) {
        return data.map((e) => Torrent.fromJson(e as Map<String, dynamic>)).toList();
      } else if (data is Map && data['torrents'] is List) {
        return (data['torrents'] as List)
            .map((e) => Torrent.fromJson(e as Map<String, dynamic>))
            .toList();
      }
    }
    return [];
  }

  static Future<Torrent?> getTorrentDetails(String compoundId) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return null;

    final response = await _http.get(
      Uri.parse('$baseUrl/api/torrents/${Uri.encodeComponent(compoundId)}'),
      headers: await _getHeaders(),
    ).timeout(_timeout);

    if (response.statusCode == 200) {
      final data = jsonDecode(response.body) as Map<String, dynamic>;
      return Torrent.fromJson(data);
    }
    return null;
  }

  static Future<List<Peer>> getTorrentPeers(String compoundId) async {
    final t = await getTorrentDetails(compoundId);
    return t?.peers ?? [];
  }

  static Future<bool> startTorrent(String compoundId) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/torrents/${Uri.encodeComponent(compoundId)}/start'),
      headers: await _getHeaders(),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  static Future<bool> stopTorrent(String compoundId) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/torrents/${Uri.encodeComponent(compoundId)}/stop'),
      headers: await _getHeaders(),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  static Future<bool> deleteTorrent(String compoundId, {bool deleteFiles = false}) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.delete(
      Uri.parse('$baseUrl/api/torrents/${Uri.encodeComponent(compoundId)}?delete_data=$deleteFiles'),
      headers: await _getHeaders(),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  static Future<bool> moveQueue(String compoundId, String direction) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/torrents/${Uri.encodeComponent(compoundId)}/queue-move'),
      headers: await _getHeaders(),
      body: jsonEncode({'direction': direction}),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  static Future<bool> setSequential(String compoundId, bool enabled) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/torrents/${Uri.encodeComponent(compoundId)}/sequential-download'),
      headers: await _getHeaders(),
      body: jsonEncode({'enabled': enabled}),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  /// Reannounce and recheck go through the bulk endpoint (there are no per-torrent routes).
  static Future<bool> _bulk(String compoundId, String action) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/torrents/bulk'),
      headers: await _getHeaders(),
      body: jsonEncode({'compound_ids': [compoundId], 'action': action}),
    ).timeout(_timeout);
    if (response.statusCode != 200) return false;
    try {
      final results = jsonDecode(response.body) as Map<String, dynamic>;
      final r = results[compoundId];
      return r == null || (r is Map && r['status'] != 'error');
    } catch (_) {
      return true;
    }
  }

  static Future<bool> reannounce(String compoundId) => _bulk(compoundId, 'reannounce');

  static Future<bool> recheck(String compoundId) => _bulk(compoundId, 'verify');

  // --- Turtle Mode ---

  static Future<bool> toggleTurtleMode(bool enabled) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/nodes/turtle-mode'),
      headers: await _getHeaders(),
      body: jsonEncode({'enabled': enabled}),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  // --- Nodes & Health ---

  static Future<List<TransmissionNode>> getNodes() async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return [];

    try {
      final response = await _http.get(
        Uri.parse('$baseUrl/api/nodes'),
        headers: await _getHeaders(),
      ).timeout(_timeout);

      if (response.statusCode == 200 && response.body.trim().startsWith('[')) {
        final data = jsonDecode(response.body);
        if (data is List) {
          return data.map((e) => TransmissionNode.fromJson(e as Map<String, dynamic>)).toList();
        }
      }
    } catch (_) {}
    return [];
  }

  static Future<List<CircuitBreakerStatus>> getCircuitBreakers() async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return [];

    try {
      final response = await _http.get(
        Uri.parse('$baseUrl/api/system/health'),
        headers: await _getHeaders(),
      ).timeout(_timeout);

      if (response.statusCode == 200 && response.body.trim().startsWith('{')) {
        final data = jsonDecode(response.body);
        if (data is Map<String, dynamic> && data['trackers'] is List) {
          return (data['trackers'] as List)
              .map((e) => CircuitBreakerStatus.fromJson(e as Map<String, dynamic>))
              .toList();
        }
      }
    } catch (_) {}
    return [];
  }

  // --- Settings & Zones ---

  static Future<Map<String, dynamic>> getSettings() async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return {};

    try {
      final response = await _http.get(
        // Zones and names only; works for every role (the full /api/settings is admin-only).
        Uri.parse('$baseUrl/api/ui/bootstrap'),
        headers: await _getHeaders(),
      ).timeout(_timeout);

      if (response.statusCode == 200 && response.body.trim().startsWith('{')) {
        return jsonDecode(response.body) as Map<String, dynamic>;
      }
    } catch (_) {}
    return {};
  }

  // --- Media Pipeline & Ghost Archive ---

  static Future<List<MediaGrab>> getMediaGrabs({String? zone, int limit = 50}) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return [];

    try {
      final queryParams = <String, String>{'limit': limit.toString()};
      if (zone != null && zone.isNotEmpty) queryParams['zone'] = zone;

      final uri = Uri.parse('$baseUrl/api/arr/pipeline').replace(queryParameters: queryParams);
      final response = await _http.get(uri, headers: await _getHeaders()).timeout(_timeout);

      if (response.statusCode == 200 && response.body.trim().startsWith('[')) {
        final data = jsonDecode(response.body);
        if (data is List) {
          return data.map((e) => MediaGrab.fromJson(e as Map<String, dynamic>)).toList();
        }
      }
    } catch (_) {}
    return [];
  }

  static Future<List<MediaGrab>> getGhostArchive({
    String? status,
    String? query,
    String? itemType,
    String? zone,
    int limit = 50,
  }) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return [];

    try {
      final queryParams = <String, String>{'limit': limit.toString()};
      if (status != null && status.isNotEmpty && status != 'all') queryParams['status'] = status;
      if (query != null && query.isNotEmpty) queryParams['q'] = query;
      if (itemType != null && itemType.isNotEmpty && itemType != 'all') queryParams['item_type'] = itemType;
      if (zone != null && zone.isNotEmpty) queryParams['zone'] = zone;

      final uri = Uri.parse('$baseUrl/api/arr/grabs').replace(queryParameters: queryParams);
      final response = await _http.get(uri, headers: await _getHeaders()).timeout(_timeout);

      if (response.statusCode == 200 && response.body.trim().startsWith('[')) {
        final data = jsonDecode(response.body);
        if (data is List) {
          return data.map((e) => MediaGrab.fromJson(e as Map<String, dynamic>)).toList();
        }
      }
    } catch (_) {}
    return [];
  }

  static Future<bool> triggerResearch(String grabId) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/arr/pipeline/${Uri.encodeComponent(grabId)}/re-search'),
      headers: await _getHeaders(),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  static Future<bool> deletePipelineItem(String grabId) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.delete(
      Uri.parse('$baseUrl/api/arr/pipeline/${Uri.encodeComponent(grabId)}'),
      headers: await _getHeaders(),
    ).timeout(_timeout);
    return response.statusCode == 200;
  }

  static Future<List<ReleaseCandidate>> searchReleases({
    required String itemType,
    int? movieId,
    int? seriesId,
    int? episodeId,
    int? albumId,
    String? zoneId,
  }) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return [];

    final queryParams = <String, String>{'item_type': itemType};
    if (movieId != null) queryParams['movie_id'] = movieId.toString();
    if (seriesId != null) queryParams['series_id'] = seriesId.toString();
    if (episodeId != null) queryParams['episode_id'] = episodeId.toString();
    if (albumId != null) queryParams['album_id'] = albumId.toString();
    if (zoneId != null && zoneId.isNotEmpty) queryParams['zone_id'] = zoneId;

    final uri = Uri.parse('$baseUrl/api/arr/search/releases').replace(queryParameters: queryParams);
    final response = await _http.get(uri, headers: await _getHeaders()).timeout(const Duration(seconds: 25));

    if (response.statusCode == 200) {
      final data = jsonDecode(response.body);
      if (data is List) {
        return data.map((e) => ReleaseCandidate.fromJson(e as Map<String, dynamic>)).toList();
      }
    }
    return [];
  }

  static Future<bool> grabRelease({
    required String itemType,
    required String guid,
    required int indexerId,
    String? zoneId,
  }) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return false;

    final response = await _http.post(
      Uri.parse('$baseUrl/api/arr/search/grab'),
      headers: await _getHeaders(),
      body: jsonEncode({
        'item_type': itemType,
        'guid': guid,
        'indexer_id': indexerId,
        ...?zoneId != null ? {'zone_id': zoneId} : null,
      }),
    ).timeout(const Duration(seconds: 25));

    return response.statusCode == 200;
  }

  // --- Health overview, bandwidth history, search ---

  /// The platform's health in one small response. Throws on failure so the caller can show
  /// that the server isn't answering.
  static Future<PlatformOverview> getOverview() async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) throw Exception('No server configured');
    final response = await _http.get(
      Uri.parse('$baseUrl/api/system/overview'),
      headers: await _getHeaders(),
    ).timeout(_timeout);
    if (response.statusCode != 200) throw Exception('Overview failed (${response.statusCode})');
    return PlatformOverview.fromJson(jsonDecode(response.body) as Map<String, dynamic>);
  }

  /// One-minute bandwidth averages the server has kept, up to 72 hours back.
  static Future<List<BandwidthPoint>> getBandwidthHistory(int hours) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) return [];
    final response = await _http.get(
      Uri.parse('$baseUrl/api/torrents/bandwidth-history').replace(queryParameters: {'hours': '$hours'}),
      headers: await _getHeaders(),
    ).timeout(_timeout);
    if (response.statusCode != 200) throw Exception('Bandwidth history failed (${response.statusCode})');
    final data = jsonDecode(response.body);
    if (data is! List) return [];
    return data.whereType<Map<String, dynamic>>().map(BandwidthPoint.fromJson).toList();
  }

  /// Search the fetchers, Sonarr, Radarr and history at once, like the web app's search.
  static Future<UniversalSearchResult> universalSearch(String query) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) throw Exception('No server configured');
    final response = await _http.get(
      Uri.parse('$baseUrl/api/search').replace(queryParameters: {'q': query}),
      headers: await _getHeaders(),
    ).timeout(const Duration(seconds: 45));
    if (response.statusCode != 200) {
      String message = 'Search failed (${response.statusCode})';
      try {
        final err = jsonDecode(response.body);
        if (err is Map && err['error'] != null) message = err['error'].toString();
      } catch (_) {}
      throw Exception(message);
    }
    return UniversalSearchResult.fromJson(jsonDecode(response.body) as Map<String, dynamic>);
  }

  // --- Notices (the bell) and saying what a download is ---

  /// The error text in a failed response, or a plain fallback.
  static String _errorText(http.Response r, String fallback) {
    try {
      final e = jsonDecode(r.body);
      if (e is Map) {
        final text = e['error'] ?? e['message'];
        if (text != null && text.toString().isNotEmpty && text != 'Forbidden') return text.toString();
        if (r.statusCode == 403) return 'Your account isn\'t allowed to do that.';
      }
    } catch (_) {}
    return '$fallback (${r.statusCode})';
  }

  static Future<Uri> _uri(String path, [Map<String, String>? query]) async {
    final baseUrl = await SessionManager.getServerUrl();
    if (baseUrl == null) throw Exception('No server configured');
    return Uri.parse('$baseUrl$path').replace(queryParameters: query);
  }

  /// Runs an action that answers `{success, message}`. Returns the message; throws with the
  /// reason when it didn't work.
  static Future<String> _action(String path, {Object? body, Duration timeout = _timeout}) async {
    final response = await _http
        .post(await _uri(path), headers: await _getHeaders(), body: body == null ? null : jsonEncode(body))
        .timeout(timeout);
    if (response.statusCode != 200) throw Exception(_errorText(response, 'That didn\'t work'));
    final data = jsonDecode(response.body);
    final message = data is Map ? (data['message']?.toString() ?? 'Done') : 'Done';
    if (data is Map && data['success'] == false) throw Exception(message);
    return message;
  }

  /// What needs attention, and what happened.
  static Future<NoticeList> getNotices() async {
    final response = await _http.get(await _uri('/api/notices'), headers: await _getHeaders()).timeout(_timeout);
    if (response.statusCode != 200) throw Exception(_errorText(response, 'Couldn\'t load notifications'));
    return NoticeList.fromJson(jsonDecode(response.body) as Map<String, dynamic>);
  }

  static Future<void> markNoticesRead() async {
    await _http.post(await _uri('/api/notices/read'), headers: await _getHeaders()).timeout(_timeout);
  }

  static Future<String> dismissNotice(int id) => _action('/api/notices/$id/dismiss');

  static Future<String> retryNoticeImport(int id) => _action('/api/notices/$id/import', timeout: const Duration(seconds: 60));

  static Future<ReplacePreview> replacePreview(int id) async {
    final response = await _http.get(await _uri('/api/notices/$id/replace'), headers: await _getHeaders()).timeout(const Duration(seconds: 60));
    if (response.statusCode != 200) throw Exception(_errorText(response, 'Couldn\'t compare the two files'));
    return ReplacePreview.fromJson(jsonDecode(response.body) as Map<String, dynamic>);
  }

  static Future<String> replaceLibraryCopy(int id) => _action('/api/notices/$id/replace', timeout: const Duration(seconds: 60));

  /// Says which movie or episodes a download or file is. With [addCatalogId], the title is
  /// added to the library first, without a search.
  static Future<String> matchNotice(
    int id, {
    required String app,
    String? zoneId,
    int? libraryId,
    int? addCatalogId,
    int? qualityProfileId,
    String? rootFolder,
    int? season,
    List<int> episodes = const [],
  }) =>
      _action(
        '/api/notices/$id/match',
        body: {
          'app': app,
          'zone_id': zoneId,
          if (addCatalogId != null)
            'add': {'catalog_id': addCatalogId, 'quality_profile_id': qualityProfileId ?? 0, 'root_folder': rootFolder ?? ''}
          else
            'id': libraryId ?? 0,
          'season': season,
          'episodes': episodes,
        },
        timeout: const Duration(seconds: 60),
      );

  /// Titles in an instance's library.
  static Future<List<LibraryItem>> searchArrLibrary(String app, String? zoneId, String query) async {
    final response = await _http
        .get(await _uri('/api/dlclient/library', {'app': app, 'zone': zoneId ?? '', 'q': query}), headers: await _getHeaders())
        .timeout(const Duration(seconds: 30));
    if (response.statusCode != 200) throw Exception(_errorText(response, 'Couldn\'t search the library'));
    final data = jsonDecode(response.body);
    return data is List ? data.whereType<Map<String, dynamic>>().map(LibraryItem.fromJson).toList() : [];
  }

  /// Titles an instance could add, and its quality profiles and library folders.
  static Future<Catalog> searchArrCatalog(String app, String? zoneId, String query) async {
    final response = await _http
        .get(await _uri('/api/dlclient/catalog', {'app': app, 'zone': zoneId ?? '', 'q': query}), headers: await _getHeaders())
        .timeout(const Duration(seconds: 30));
    if (response.statusCode != 200) throw Exception(_errorText(response, 'Couldn\'t search for new titles'));
    return Catalog.fromJson(jsonDecode(response.body) as Map<String, dynamic>);
  }

  /// Where a movie (TMDB id) or show (TVDB id) can be added, and with what.
  static Future<List<AddTarget>> getAddTargets(String app, int id) async {
    final response = await _http
        .get(await _uri('/api/search/add', {'app': app, 'id': '$id'}), headers: await _getHeaders())
        .timeout(const Duration(seconds: 30));
    if (response.statusCode != 200) throw Exception(_errorText(response, 'Couldn\'t ask where it can be added'));
    final data = jsonDecode(response.body);
    return data is List ? data.whereType<Map<String, dynamic>>().map(AddTarget.fromJson).toList() : [];
  }

  static Future<String> addTitle({
    required String app,
    String? zoneId,
    required int catalogId,
    required int qualityProfileId,
    required String rootFolder,
    required bool search,
    String? episodes,
  }) =>
      _action(
        '/api/search/add',
        body: {
          'app': app,
          'zone_id': zoneId,
          'catalog_id': catalogId,
          'quality_profile_id': qualityProfileId,
          'root_folder': rootFolder,
          'search': search,
          'episodes': ?episodes,
        },
        timeout: const Duration(seconds: 60),
      );

  /// The Radarr and Sonarr instances Conduit downloads for.
  static Future<List<PickTarget>> getPickTargets() async {
    final response = await _http.get(await _uri('/api/dlclient/instances'), headers: await _getHeaders()).timeout(_timeout);
    if (response.statusCode != 200) return [];
    final data = jsonDecode(response.body);
    if (data is! List) return [];
    return data
        .whereType<Map<String, dynamic>>()
        .where((i) => (i['app'] == 'radarr' || i['app'] == 'sonarr') && i['config'] is Map && i['config']['arr_client_id'] != null)
        .map((i) => PickTarget(i['app'].toString(), i['zone_id']?.toString(), i['name']?.toString() ?? i['app'].toString()))
        .toList();
  }

  /// Imports a download Conduit handled as the item it was grabbed for.
  static Future<String> importGrab(String grabId) => _action('/api/arr/pipeline/${Uri.encodeComponent(grabId)}/import', timeout: const Duration(seconds: 60));
}
