import 'dart:io';
import 'package:material_ui/material_ui.dart';
import 'package:provider/provider.dart';
import 'core/theme/conduit_theme.dart';
import 'providers/app_lock_provider.dart';
import 'providers/auth_provider.dart';
import 'providers/telemetry_provider.dart';
import 'providers/torrents_provider.dart';
import 'providers/nodes_provider.dart';
import 'ui/screens/setup_wizard_screen.dart';
import 'ui/screens/main_navigation_screen.dart';
import 'ui/screens/lock_screen.dart';
import 'core/network/cert_pins.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  // Normal certificate checks, plus any self-signed certificate the user has confirmed.
  await CertPins.load();
  HttpOverrides.global = ConduitHttpOverrides();
  runApp(const ConduitApp());
}

class ConduitApp extends StatelessWidget {
  const ConduitApp({super.key});

  @override
  Widget build(BuildContext context) {
    return MultiProvider(
      providers: [
        // Not lazy: it has to hear the back button and the app being left before anything else.
        ChangeNotifierProvider(lazy: false, create: (_) => AppLockProvider()..load()),
        ChangeNotifierProvider(create: (_) => AuthProvider()..checkAuth()),
        ChangeNotifierProvider(create: (_) => TelemetryProvider()),
        ChangeNotifierProvider(create: (_) => TorrentsProvider()),
        ChangeNotifierProvider(create: (_) => NodesProvider()),
      ],
      child: MaterialApp(
        title: 'Conduit Mobile',
        debugShowCheckedModeBanner: false,
        theme: ConduitTheme.darkTheme,
        builder: (_, child) => AppLockGate(child: child ?? const SizedBox.shrink()),
        home: const AuthGate(),
      ),
    );
  }
}

class AuthGate extends StatelessWidget {
  const AuthGate({super.key});

  @override
  Widget build(BuildContext context) {
    final auth = context.watch<AuthProvider>();

    if (auth.status == AuthStatus.unknown) {
      return const Scaffold(
        body: Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text('🐕', style: TextStyle(fontSize: 40)),
              SizedBox(height: 16),
              CircularProgressIndicator(),
            ],
          ),
        ),
      );
    }

    if (auth.isAuthenticated && auth.isSetupCompleted) {
      return const MainNavigationScreen();
    }

    return const SetupWizardScreen();
  }
}
