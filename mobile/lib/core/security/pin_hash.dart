import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';
import 'package:crypto/crypto.dart';

/// Turns a PIN into something that can be checked but not read back. A PIN is short, so this is
/// deliberately slow, and what it makes is kept in the phone's keystore.
class PinHash {
  static const int _rounds = 60000;

  static String newSalt() {
    final random = Random.secure();
    return base64Encode(List<int>.generate(16, (_) => random.nextInt(256)));
  }

  /// PBKDF2-HMAC-SHA256, one block. Takes a record so it can run in the background (`compute`).
  static String derive(({String pin, String salt, int rounds}) input) {
    final hmac = Hmac(sha256, utf8.encode(input.pin));
    var u = Uint8List.fromList(hmac.convert([...base64Decode(input.salt), 0, 0, 0, 1]).bytes);
    final out = Uint8List.fromList(u);
    for (var i = 1; i < input.rounds; i++) {
      u = Uint8List.fromList(hmac.convert(u).bytes);
      for (var j = 0; j < out.length; j++) {
        out[j] ^= u[j];
      }
    }
    return base64Encode(out);
  }

  static ({String pin, String salt, int rounds}) input(String pin, String salt) => (pin: pin, salt: salt, rounds: _rounds);

  /// Compares every byte, so the time it takes says nothing about how much was right.
  static bool same(String a, String b) {
    if (a.length != b.length) return false;
    var diff = 0;
    for (var i = 0; i < a.length; i++) {
      diff |= a.codeUnitAt(i) ^ b.codeUnitAt(i);
    }
    return diff == 0;
  }
}
