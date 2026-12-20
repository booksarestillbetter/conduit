import 'package:material_ui/material_ui.dart';

import '../../core/network/cert_pins.dart';

/// The server's certificate isn't one the phone trusts (usually a home server's self-signed
/// one). Show its fingerprint and let the user decide whether to trust it for this server.
/// Returns true when the user chose to trust it.
Future<bool> offerToTrustCertificate(BuildContext context, String server) async {
  final uri = Uri.tryParse(server);
  if (uri == null || uri.scheme != 'https' || uri.host.isEmpty) return false;
  final port = uri.hasPort ? uri.port : 443;
  final cert = await CertPins.fetchUntrusted(uri.host, port);
  if (cert == null || !context.mounted) return false;
  final fp = CertPins.fingerprint(cert);
  final ok = await showDialog<bool>(
    context: context,
    builder: (ctx) => AlertDialog(
      title: const Text('Trust this certificate?'),
      content: SingleChildScrollView(
        child: Text(
          '${uri.host}:$port uses a certificate this phone doesn\'t recognise, which is normal '
          'for a self-signed home server.\n\nOnly trust it if this fingerprint matches the one '
          'of your server\'s certificate (openssl x509 -noout -fingerprint -sha256 -in cert.pem):\n\nSHA-256\n$fp\n\n'
          'Issued to: ${cert.subject}',
        ),
      ),
      actions: [
        TextButton(onPressed: () => Navigator.pop(ctx, false), child: const Text('Cancel')),
        TextButton(onPressed: () => Navigator.pop(ctx, true), child: const Text('Trust')),
      ],
    ),
  );
  if (ok != true) return false;
  await CertPins.trust(uri.host, port, fp);
  return true;
}
