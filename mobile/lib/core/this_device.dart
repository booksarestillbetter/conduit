import 'dart:io';
import 'dart:math';

import 'package:device_info_plus/device_info_plus.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// How this phone or tablet shows up in Conduit's list of paired devices.
class ThisDevice {
  const ThisDevice({required this.id, required this.name, required this.platform});

  /// Made up when the app first needs it, so pairing again replaces the old entry. It isn't
  /// taken from the phone and says nothing about it.
  final String id;
  final String name;
  final String platform;

  static const _key = 'conduit_install_id';

  static Future<ThisDevice> load() async {
    final prefs = await SharedPreferences.getInstance();
    var id = prefs.getString(_key);
    if (id == null) {
      final random = Random.secure();
      id = List.generate(16, (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0')).join();
      await prefs.setString(_key, id);
    }
    return ThisDevice(id: id, name: await _model(), platform: Platform.operatingSystem);
  }

  static Future<String> _model() async {
    try {
      if (Platform.isAndroid) return (await DeviceInfoPlugin().androidInfo).model;
      if (Platform.isIOS) return (await DeviceInfoPlugin().iosInfo).modelName;
    } catch (_) {}
    return 'Mobile app';
  }
}
