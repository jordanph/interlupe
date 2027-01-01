#import <CoreWLAN/CoreWLAN.h>

#import <CoreLocation/CoreLocation.h>

// Called on the main run loop. Keep the manager alive while the system sheet
// is open. Wi-Fi discovery only needs authorization, never location updates.
int wifi_permission(bool request) {
    static CLLocationManager *manager;
    if (!manager) manager = [CLLocationManager new];
    switch (manager.authorizationStatus) {
        case kCLAuthorizationStatusAuthorized: return 0;
        case kCLAuthorizationStatusNotDetermined:
            if (request) [manager requestWhenInUseAuthorization];
            return 7;
        default: return 6;
    }
}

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
        BOOL readable = NO;
        for (CWNetwork *network in networks) {
            if (!network.ssidData.length) continue;
            readable = YES;
            if (![network.ssidData isEqualToData:ssid]) continue;
            found = YES;
            if (network.wlanChannel.channelBand != kCWChannelBand2GHz ||
                ![network supportsSecurity:kCWSecurityWPA2Personal]) continue;
            if (!best || network.rssiValue > best.rssiValue) best = network;
        }
        if (networks.count && !readable) return 6;
        if (!best) return found ? 4 : 3;

        NSString *key = [[NSString alloc] initWithBytes:password length:passwordLen
                                              encoding:NSUTF8StringEncoding];
        if (!key) return 5;
        // Force a fresh join even when the Mac is already on this network.
        [wifi disassociate];
        return [wifi associateToNetwork:best password:key error:NULL] ? 0 : 5;
    }
}

#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
void video_preview(const char *input, const char *output) {
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithPath:[NSString stringWithUTF8String:input]];
        AVAssetImageGenerator *gen = [[AVAssetImageGenerator alloc] initWithAsset:[AVURLAsset URLAssetWithURL:url options:nil]];
        gen.maximumSize = CGSizeMake(224,126);
        gen.appliesPreferredTrackTransform = YES;
        CGImageRef frame = [gen copyCGImageAtTime:kCMTimeZero actualTime:NULL error:NULL];
        if (!frame) return;
        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithCGImage:frame];
        CGImageRelease(frame);
        [[bitmap representationUsingType:NSBitmapImageFileTypeJPEG properties:@{}]
            writeToFile:[NSString stringWithUTF8String:output] atomically:YES];
    }
}

int join_private(const char *prefix, const char *password) {
    @autoreleasepool {
        CWInterface *wifi = [[CWWiFiClient sharedWiFiClient] interface];
        if (!wifi.powerOn) return 1;
        NSString *start = [NSString stringWithUTF8String:prefix];
        NSSet<CWNetwork *> *networks = [wifi scanForNetworksWithSSID:nil error:NULL];
        if (!networks) return 2;
        CWNetwork *best = nil;
        for (CWNetwork *n in networks) {
            if (![n.ssid hasPrefix:start] || ![n supportsSecurity:kCWSecurityWPA2Personal]) continue;
            NSInteger rank = [[n.ssid substringFromIndex:start.length] integerValue];
            if (rank < 1 || rank >= 200 || ![n.ssid isEqualToString:[start stringByAppendingFormat:@"%ld",(long)rank]]) continue;
            if (!best || [n.ssid compare:best.ssid options:NSNumericSearch] == NSOrderedAscending) best = n;
        }
        if (!best) return 3;
        return [wifi associateToNetwork:best password:[NSString stringWithUTF8String:password] error:NULL] ? 0 : 5;
    }
}
