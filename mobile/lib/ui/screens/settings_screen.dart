import 'package:material_ui/material_ui.dart';
import '../../core/network/cert_pins.dart';
import '../widgets/trust_certificate_dialog.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../layout/adaptive.dart';
import '../../providers/auth_provider.dart';
import '../../providers/telemetry_provider.dart';
import '../../providers/app_lock_provider.dart';
import '../widgets/app_lock_card.dart';
import 'qr_scanner_screen.dart';
import '../../core/app_version.dart';

class SettingsScreen extends StatelessWidget {
  const SettingsScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final auth = context.watch<AuthProvider>();
    final telemetry = context.watch<TelemetryProvider>();

    return Scaffold(
      appBar: AppBar(
        title: const Text('Conduit Mobile Settings'),
      ),
      body: ReadableWidth(maxWidth: 680, child: ListView(
        padding: const EdgeInsets.all(16),
        children: [
          // Connection Info Card
          Card(
            child: Padding(
              padding: const EdgeInsets.all(16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  const Row(
                    children: [
                      Icon(Icons.dns, size: 18, color: ConduitColors.brandLight),
                      SizedBox(width: 8),
                      Text(
                        'Connected Server',
                        style: TextStyle(
                          color: ConduitColors.textPrimary,
                          fontSize: 14,
                          fontWeight: FontWeight.bold,
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  Text(
                    auth.serverUrl ?? 'Not connected',
                    style: const TextStyle(
                      color: ConduitColors.textSecondary,
                      fontSize: 13,
                      fontFamily: 'monospace',
                    ),
                  ),
                  const SizedBox(height: 4),
                  Row(
                    children: [
                      Container(
                        width: 8,
                        height: 8,
                        decoration: BoxDecoration(
                          color: telemetry.isConnected ? ConduitColors.success : ConduitColors.error,
                          shape: BoxShape.circle,
                        ),
                      ),
                      const SizedBox(width: 6),
                      Text(
                        telemetry.isConnected ? 'Connected to Conduit' : 'Not connected',
                        style: TextStyle(
                          color: telemetry.isConnected ? ConduitColors.successLight : ConduitColors.errorLight,
                          fontSize: 11,
                        ),
                      ),
                    ],
                  ),
                  if (auth.username != null) ...[
                    const SizedBox(height: 8),
                    Text(
                      'Authenticated as: ${auth.username}',
                      style: const TextStyle(color: ConduitColors.textMuted, fontSize: 12),
                    ),
                  ],
                ],
              ),
            ),
          ),

          const SizedBox(height: 16),

          // Re-Pair QR Code Button
          Card(
            child: ListTile(
              leading: const Icon(Icons.qr_code_scanner, color: ConduitColors.brandLight),
              title: const Text('Re-Pair Device', style: TextStyle(fontSize: 13.5, fontWeight: FontWeight.w600)),
              subtitle: const Text('Scan a new QR code from Conduit Web', style: TextStyle(fontSize: 11, color: ConduitColors.textMuted)),
              trailing: const Icon(Icons.chevron_right, color: ConduitColors.textMuted),
              onTap: () async {
                final result = await Navigator.push<Map<String, String>>(
                  context,
                  MaterialPageRoute(builder: (_) => const QrScannerScreen()),
                );
                if (result != null && context.mounted) {
                  final auth = context.read<AuthProvider>();
                  final server = result['server_url']!;
                  final code = result['pair_code']!;
                  var ok = await auth.pairWithQr(serverUrl: server, pairCode: code);
                  if (!ok &&
                      context.mounted &&
                      CertPins.looksLikeCertError(auth.errorMessage ?? '') &&
                      await offerToTrustCertificate(context, server)) {
                    ok = await auth.pairWithQr(serverUrl: server, pairCode: code);
                  }
                  if (context.mounted) {
                    ScaffoldMessenger.of(context).showSnackBar(
                      SnackBar(content: Text(ok
                          ? 'Device paired successfully!'
                          : (auth.errorMessage ?? 'Pairing failed. Please check the QR code.'))),
                    );
                  }
                }
              },
            ),
          ),

          const SizedBox(height: 12),

          const AppLockCard(),

          const SizedBox(height: 12),

          // Disconnect Session Button
          Card(
            child: ListTile(
              leading: const Icon(Icons.logout, color: ConduitColors.errorLight),
              title: const Text('Disconnect from Conduit', style: TextStyle(fontSize: 13.5, color: ConduitColors.errorLight, fontWeight: FontWeight.w600)),
              subtitle: const Text('Signs this device out, here and on the server', style: TextStyle(fontSize: 11, color: ConduitColors.textMuted)),
              onTap: () {
                showDialog(
                  context: context,
                  builder: (ctx) => AlertDialog(
                    backgroundColor: ConduitColors.surface,
                    title: const Text('Disconnect Conduit?'),
                    content: const Text('You will need to scan a new QR code or enter credentials to reconnect.'),
                    actions: [
                      TextButton(
                        onPressed: () => Navigator.pop(ctx),
                        child: const Text('Cancel', style: TextStyle(color: ConduitColors.textMuted)),
                      ),
                      ElevatedButton(
                        style: ElevatedButton.styleFrom(backgroundColor: ConduitColors.error),
                        onPressed: () async {
                          Navigator.pop(ctx);
                          final lock = context.read<AppLockProvider>();
                          await context.read<AuthProvider>().logout();
                          await lock.reset();
                        },
                        child: const Text('Disconnect'),
                      ),
                    ],
                  ),
                );
              },
            ),
          ),

          const SizedBox(height: 32),

          // App Info
          const Center(
            child: Column(
              children: [
                Text('🐕', style: TextStyle(fontSize: 24)),
                SizedBox(height: 6),
                Text(
                  'Conduit Mobile v$appVersion',
                  style: TextStyle(
                    color: ConduitColors.textSecondary,
                    fontSize: 12,
                    fontWeight: FontWeight.bold,
                  ),
                ),
                SizedBox(height: 2),
                Text(
                  'Flutter Client for Conduit Media Automation Stack',
                  style: TextStyle(color: ConduitColors.textMuted, fontSize: 10.5),
                ),
              ],
            ),
          ),
        ],
      )),
    );
  }
}
