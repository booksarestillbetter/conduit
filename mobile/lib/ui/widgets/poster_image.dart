import 'package:material_ui/material_ui.dart';
import '../../core/storage/session_manager.dart';

/// A poster loaded through Conduit's `/api/posters` proxy (cached on the server, signed in with
/// the session), like the web UI, rather than straight from TMDB/Plex on the phone.
class PosterImage extends StatelessWidget {
  final String url;
  final double? width;
  final double? height;
  final BoxFit? fit;
  final ImageErrorWidgetBuilder? errorBuilder;

  const PosterImage(this.url, {super.key, this.width, this.height, this.fit, this.errorBuilder});

  static Future<(String, String?)?> _session() async {
    final base = await SessionManager.getServerUrl();
    if (base == null) return null;
    return (base, await SessionManager.getAuthToken());
  }

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<(String, String?)?>(
      future: _session(),
      builder: (context, snap) {
        if (snap.connectionState != ConnectionState.done) {
          return SizedBox(width: width, height: height);
        }
        final session = snap.data;
        // Paths the server already serves (e.g. /api/posters?...) and remote URLs both go
        // through the server; without a session there is nothing to load them with.
        if (session == null) {
          return errorBuilder?.call(context, 'not signed in', null) ?? SizedBox(width: width, height: height);
        }
        final (base, token) = session;
        final src = url.startsWith('/') ? '$base$url' : '$base/api/posters?url=${Uri.encodeComponent(url)}';
        return Image.network(
          src,
          width: width,
          height: height,
          fit: fit,
          headers: token != null && token.isNotEmpty ? {'Authorization': 'Bearer $token'} : null,
          errorBuilder: errorBuilder,
        );
      },
    );
  }
}
