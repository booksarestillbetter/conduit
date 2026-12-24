import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import '../../core/constants/app_colors.dart';
import '../layout/adaptive.dart';
import '../../core/network/cert_pins.dart';
import '../widgets/trust_certificate_dialog.dart';
import '../../providers/auth_provider.dart';
import '../../providers/nodes_provider.dart';
import '../../providers/torrents_provider.dart';
import 'main_navigation_screen.dart';
import 'qr_scanner_screen.dart';

class SetupWizardScreen extends StatefulWidget {
  final bool isModalRerun;

  const SetupWizardScreen({super.key, this.isModalRerun = false});

  @override
  State<SetupWizardScreen> createState() => _SetupWizardScreenState();
}

class _SetupWizardScreenState extends State<SetupWizardScreen> {
  final PageController _pageController = PageController();
  int _currentStep = 0;
  final int _totalSteps = 2;

  // Step 1: Connect form controllers
  final _serverController = TextEditingController(text: 'https://conduit.example.com');
  final _usernameController = TextEditingController();
  final _passwordController = TextEditingController();
  final _totpController = TextEditingController();
  bool _showManualForm = false;
  bool _isConnecting = false;
  String? _connectError;

  @override
  void dispose() {
    _pageController.dispose();
    _serverController.dispose();
    _usernameController.dispose();
    _passwordController.dispose();
    _totpController.dispose();
    super.dispose();
  }

  void _nextPage() {
    if (_currentStep < _totalSteps - 1) {
      _pageController.nextPage(
        duration: const Duration(milliseconds: 300),
        curve: Curves.easeInOut,
      );
    }
  }

  void _previousPage() {
    if (_currentStep > 0) {
      _pageController.previousPage(
        duration: const Duration(milliseconds: 300),
        curve: Curves.easeInOut,
      );
    }
  }

  Future<void> _startQrPairing() async {
    final result = await Navigator.push<Map<String, String>>(
      context,
      MaterialPageRoute(builder: (_) => const QrScannerScreen()),
    );

    if (result != null && mounted) {
      var serverUrl = result['server_url']!;
      final pairCode = result['pair_code']!;

      if (serverUrl.contains('0.0.0.0') || serverUrl.contains('127.0.0.1') || serverUrl.contains('localhost')) {
        serverUrl = _serverController.text.trim().isNotEmpty
            ? _serverController.text.trim()
            : 'https://conduit.example.com';
      }

      setState(() {
        _isConnecting = true;
        _connectError = null;
      });

      await _pair(serverUrl, pairCode);
    }
  }

  Future<void> _pair(String serverUrl, String pairCode, {bool askedToTrust = false}) async {
    final auth = context.read<AuthProvider>();
    final success = await auth.pairWithQr(
      serverUrl: serverUrl,
      pairCode: pairCode,
    );

    if (!mounted) return;
    if (success) {
      setState(() => _isConnecting = false);
      await _finishSetup();
    } else if (!askedToTrust &&
        CertPins.looksLikeCertError(auth.errorMessage ?? '') &&
        await _offerToTrust(serverUrl)) {
      // The TLS handshake failed before the request was sent, so the pairing code is still unused.
      await _pair(serverUrl, pairCode, askedToTrust: true);
    } else {
      setState(() {
        _isConnecting = false;
        _connectError = auth.errorMessage ?? 'Pairing failed. Please check QR code.';
      });
    }
  }

  Future<void> _submitManualLogin() async {
    final server = _serverController.text.trim();
    final user = _usernameController.text.trim();
    final pass = _passwordController.text;
    final totp = _totpController.text.trim();

    if (server.isEmpty || user.isEmpty || pass.isEmpty) {
      setState(() => _connectError = 'Please provide Server URL, Username, and Password');
      return;
    }

    setState(() {
      _isConnecting = true;
      _connectError = null;
    });

    final auth = context.read<AuthProvider>();
    final success = await auth.login(
      serverUrl: server,
      username: user,
      password: pass,
      totpCode: totp.isNotEmpty ? totp : null,
    );

    if (mounted) {
      setState(() => _isConnecting = false);
      if (success) {
        await _finishSetup();
      } else if (CertPins.looksLikeCertError(auth.errorMessage ?? '') && await _offerToTrust(server)) {
        await _submitManualLogin();
      } else {
        setState(() => _connectError = auth.errorMessage ?? 'Login failed. Check server address and credentials.');
      }
    }
  }

  Future<bool> _offerToTrust(String server) => offerToTrustCertificate(context, server);

  Future<void> _finishSetup() async {
    final auth = context.read<AuthProvider>();
    await auth.completeSetup();

    // Hydrate providers
    if (mounted) {
      context.read<TorrentsProvider>().fetchTorrents();
      context.read<NodesProvider>().fetchAll();

      if (widget.isModalRerun) {
        Navigator.pop(context);
      } else {
        Navigator.pushReplacement(
          context,
          MaterialPageRoute(builder: (_) => const MainNavigationScreen()),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final auth = context.watch<AuthProvider>();

    return Scaffold(
      backgroundColor: ConduitColors.surface,
      appBar: AppBar(
        backgroundColor: Colors.transparent,
        elevation: 0,
        leading: _currentStep > 0
            ? IconButton(
                icon: const Icon(Icons.arrow_back),
                onPressed: _previousPage,
              )
            : (widget.isModalRerun
                ? IconButton(
                    icon: const Icon(Icons.close),
                    onPressed: () => Navigator.pop(context),
                  )
                : null),
        title: Text(
          'Connect to Conduit (${_currentStep + 1}/$_totalSteps)',
          style: const TextStyle(fontSize: 14, color: ConduitColors.textMuted),
        ),
        actions: [
          if (_currentStep > 0 && _currentStep < _totalSteps - 1 && auth.isAuthenticated)
            TextButton(
              onPressed: _nextPage,
              child: const Text('Skip', style: TextStyle(color: ConduitColors.brandLight)),
            ),
        ],
      ),
      body: ReadableWidth(maxWidth: 560, child: SafeArea(
        child: Column(
          children: [
            // Step Progress Bar
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 8),
              child: Row(
                children: List.generate(_totalSteps, (index) {
                  final isDone = index < _currentStep;
                  final isCurrent = index == _currentStep;
                  return Expanded(
                    child: Container(
                      margin: const EdgeInsets.symmetric(horizontal: 2),
                      height: 4,
                      decoration: BoxDecoration(
                        color: isDone || isCurrent ? ConduitColors.brandLight : ConduitColors.border,
                        borderRadius: BorderRadius.circular(2),
                      ),
                    ),
                  );
                }),
              ),
            ),

            Expanded(
              child: PageView(
                controller: _pageController,
                physics: const NeverScrollableScrollPhysics(),
                onPageChanged: (idx) => setState(() => _currentStep = idx),
                children: [
                  _buildStep0Welcome(),
                  _buildStep1Connect(auth),
                ],
              ),
            ),
          ],
        ),
      )),
    );
  }

  // --- Step 0: Welcome ---
  Widget _buildStep0Welcome() {
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 28, vertical: 16),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          const Spacer(),
          Container(
            padding: const EdgeInsets.all(24),
            decoration: BoxDecoration(
              color: ConduitColors.card,
              shape: BoxShape.circle,
              border: Border.all(color: ConduitColors.brandLight.withValues(alpha: 0.3), width: 2),
            ),
            child: const Text('🐕', style: TextStyle(fontSize: 56)),
          ),
          const SizedBox(height: 24),
          const Text(
            'Welcome to Conduit',
            style: TextStyle(
              fontSize: 26,
              fontWeight: FontWeight.w900,
              color: ConduitColors.textPrimary,
              letterSpacing: -0.5,
            ),
          ),
          const SizedBox(height: 10),
          const Text(
            'Your intelligent torrent swarm controller & media lifecycle automation stack.',
            textAlign: TextAlign.center,
            style: TextStyle(
              fontSize: 14,
              color: ConduitColors.textSecondary,
              height: 1.4,
            ),
          ),
          const SizedBox(height: 32),

          // Highlights
          _buildHighlightTile(
            icon: Icons.hub_outlined,
            title: 'Unified Swarm Control',
            subtitle: 'Monitor and orchestrate multiple Transmission, qBittorrent & Deluge nodes.',
          ),
          const SizedBox(height: 12),
          _buildHighlightTile(
            icon: Icons.auto_awesome_outlined,
            title: 'Living Media Pipeline',
            subtitle: 'Automated Sonarr, Radarr, and Lidarr webhook & grab tracking.',
          ),
          const SizedBox(height: 12),
          _buildHighlightTile(
            icon: Icons.security_outlined,
            title: 'Tracker Circuit Breakers',
            subtitle: 'Proactively trips failing tracker swarms to protect your ratio.',
          ),

          const Spacer(),
          SizedBox(
            width: double.infinity,
            height: 50,
            child: ElevatedButton(
              onPressed: _nextPage,
              style: ElevatedButton.styleFrom(
                backgroundColor: ConduitColors.brandLight,
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(12)),
              ),
              child: const Text('Get Started', style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold)),
            ),
          ),
          const SizedBox(height: 16),
        ],
      ),
    );
  }

  Widget _buildHighlightTile({required IconData icon, required String title, required String subtitle}) {
    return Container(
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: ConduitColors.card,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: ConduitColors.border),
      ),
      child: Row(
        children: [
          Container(
            padding: const EdgeInsets.all(8),
            decoration: BoxDecoration(
              color: ConduitColors.brandLight.withValues(alpha: 0.15),
              borderRadius: BorderRadius.circular(8),
            ),
            child: Icon(icon, color: ConduitColors.brandLight, size: 20),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(title, style: const TextStyle(fontSize: 13, fontWeight: FontWeight.bold, color: ConduitColors.textPrimary)),
                Text(subtitle, style: const TextStyle(fontSize: 11, color: ConduitColors.textMuted)),
              ],
            ),
          ),
        ],
      ),
    );
  }

  // --- Step 1: Connect Server ---
  Widget _buildStep1Connect(AuthProvider auth) {
    if (auth.isAuthenticated) {
      return Padding(
        padding: const EdgeInsets.all(28),
        child: Column(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            const Spacer(),
            const Icon(Icons.check_circle, size: 64, color: ConduitColors.success),
            const SizedBox(height: 16),
            const Text(
              'Server Connected',
              style: TextStyle(fontSize: 20, fontWeight: FontWeight.bold, color: ConduitColors.textPrimary),
            ),
            const SizedBox(height: 8),
            Text(
              'Connected to ${auth.serverUrl}\nas ${auth.username ?? "user"}',
              textAlign: TextAlign.center,
              style: const TextStyle(color: ConduitColors.textSecondary, fontSize: 13),
            ),
            const Spacer(),
            SizedBox(
              width: double.infinity,
              height: 48,
              child: ElevatedButton(
                onPressed: _finishSetup,
                child: const Text('Continue'),
              ),
            ),
            const SizedBox(height: 12),
            TextButton(
              onPressed: () => auth.logout(),
              child: const Text('Change Server / Re-authenticate', style: TextStyle(color: ConduitColors.textMuted)),
            ),
          ],
        ),
      );
    }

    return ListView(
      padding: const EdgeInsets.all(24),
      children: [
        const Text(
          'Connect to Conduit',
          style: TextStyle(fontSize: 22, fontWeight: FontWeight.bold, color: ConduitColors.textPrimary),
        ),
        const SizedBox(height: 6),
        const Text(
          'Pair with your existing Conduit server instance using a fast QR scan from the Web UI, or enter credentials manually.',
          style: TextStyle(color: ConduitColors.textSecondary, fontSize: 13, height: 1.4),
        ),
        const SizedBox(height: 24),

        // QR Scan Button (Primary)
        Container(
          padding: const EdgeInsets.all(16),
          decoration: BoxDecoration(
            color: ConduitColors.card,
            borderRadius: BorderRadius.circular(16),
            border: Border.all(color: ConduitColors.brandLight.withValues(alpha: 0.3)),
          ),
          child: Column(
            children: [
              const Icon(Icons.qr_code_scanner, size: 48, color: ConduitColors.brandLight),
              const SizedBox(height: 12),
              const Text(
                'Instant QR Pairing',
                style: TextStyle(fontSize: 16, fontWeight: FontWeight.bold, color: ConduitColors.textPrimary),
              ),
              const SizedBox(height: 6),
              const Text(
                'Open your Conduit Web UI > Click Profile > Scan the on-screen QR code.',
                textAlign: TextAlign.center,
                style: TextStyle(fontSize: 12, color: ConduitColors.textMuted),
              ),
              const SizedBox(height: 16),
              SizedBox(
                width: double.infinity,
                child: ElevatedButton.icon(
                  onPressed: _isConnecting ? null : _startQrPairing,
                  icon: const Icon(Icons.camera_alt_outlined),
                  label: const Text('Scan QR Code Now'),
                  style: ElevatedButton.styleFrom(
                    backgroundColor: ConduitColors.brandLight,
                    padding: const EdgeInsets.symmetric(vertical: 12),
                  ),
                ),
              ),
            ],
          ),
        ),

        const SizedBox(height: 20),

        // Manual Login Accordion / Toggle
        TextButton.icon(
          onPressed: () => setState(() => _showManualForm = !_showManualForm),
          icon: Icon(_showManualForm ? Icons.keyboard_arrow_up : Icons.keyboard_arrow_down),
          label: Text(
            _showManualForm ? 'Hide Manual Server Connection' : 'Or connect manually with Server URL & Password',
            style: const TextStyle(color: ConduitColors.textMuted, fontSize: 12),
          ),
        ),

        if (_showManualForm) ...[
          const SizedBox(height: 12),
          TextField(
            controller: _serverController,
            decoration: const InputDecoration(
              labelText: 'Server URL',
              hintText: 'https://conduit.example.com',
              prefixIcon: Icon(Icons.dns_outlined, size: 18),
            ),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _usernameController,
            decoration: const InputDecoration(
              labelText: 'Username',
              prefixIcon: Icon(Icons.person_outline, size: 18),
            ),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _passwordController,
            obscureText: true,
            decoration: const InputDecoration(
              labelText: 'Password',
              prefixIcon: Icon(Icons.lock_outline, size: 18),
            ),
          ),
          const SizedBox(height: 10),
          TextField(
            controller: _totpController,
            keyboardType: TextInputType.number,
            autofocus: context.watch<AuthProvider>().needsTotp,
            decoration: InputDecoration(
              labelText: context.watch<AuthProvider>().needsTotp
                  ? '2FA code (needed for this account)'
                  : '2FA code (only if your account uses it)',
              prefixIcon: const Icon(Icons.pin_outlined, size: 18),
            ),
          ),
          const SizedBox(height: 16),
          SizedBox(
            width: double.infinity,
            child: ElevatedButton(
              onPressed: _isConnecting ? null : _submitManualLogin,
              child: _isConnecting
                  ? const SizedBox(width: 16, height: 16, child: CircularProgressIndicator(strokeWidth: 2))
                  : const Text('Connect & Authenticate'),
            ),
          ),
        ],

        if (_connectError != null) ...[
          const SizedBox(height: 16),
          Container(
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: ConduitColors.error.withValues(alpha: 0.15),
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: ConduitColors.error.withValues(alpha: 0.4)),
            ),
            child: Row(
              children: [
                const Icon(Icons.error_outline, size: 18, color: ConduitColors.error),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(_connectError!, style: const TextStyle(color: ConduitColors.error, fontSize: 12)),
                ),
              ],
            ),
          ),
        ],
      ],
    );
  }
}
