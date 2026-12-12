#import <CoreWLAN/CoreWLAN.h>

// Return only status codes. Keep credentials and system error details out of logs.
int test_wifi(const uint8_t *name, size_t nameLen, const uint8_t *password,
              size_t passwordLen, bool hidden) {
    @autoreleasepool {
        CWInterface *wifi = [[CWWiFiClient sharedWiFiClient] interface];
        if (![wifi powerOn]) return 1;

        NSData *ssid = [NSData dataWithBytes:name length:nameLen];
        NSSet<CWNetwork *> *networks = [wifi scanForNetworksWithSSID:ssid
                                                      includeHidden:hidden
                                                              error:NULL];
        if (!networks) return 2;
        CWNetwork *best = nil;
        BOOL found = NO;
        for (CWNetwork *network in networks) {
            if (![network.ssidData isEqualToData:ssid]) continue;
            found = YES;
            if (network.wlanChannel.channelBand != kCWChannelBand2GHz ||
                ![network supportsSecurity:kCWSecurityWPA2Personal]) continue;
            if (!best || network.rssiValue > best.rssiValue) best = network;
        }
        if (!best) return found ? 4 : 3;

        NSString *key = [[NSString alloc] initWithBytes:password length:passwordLen
                                              encoding:NSUTF8StringEncoding];
        if (!key) return 5;
        // Force a fresh join even when the Mac is already on this network.
        [wifi disassociate];
        return [wifi associateToNetwork:best password:key error:NULL] ? 0 : 5;
    }
}
