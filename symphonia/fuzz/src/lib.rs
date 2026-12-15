pub mod demuxer;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioCodecParameters;
use symphonia::core::codecs::registry::RegisterableAudioDecoder;
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatReader;
use symphonia::core::packet::Packet;
use symphonia::core::units::{Duration, Timestamp};

pub fn fuzz_audio_decoder<D: RegisterableAudioDecoder>(
    params: &AudioCodecParameters,
    packet_data: Vec<u8>,
) {
    if let Ok(mut decoder) = D::try_registry_new(params, &Default::default()) {
        let packet = Packet::new(0, Timestamp::ZERO, Duration::ZERO, packet_data);
        let _ = decoder.decode(&packet);
    }
}

const MAX_PACKETS: usize = 256;

/// Decodes the packets that a demuxer produces with the decoders that the registry picks for the
/// parameters of the tracks.
pub fn decode_all_packets(mut reader: Box<dyn FormatReader + '_>) {
    let mut decoders = std::collections::HashMap::new();

    for track in reader.tracks() {
        if let Some(CodecParameters::Audio(params)) = track.codec_params.as_ref() {
            if let Ok(decoder) =
                symphonia::default::get_codecs().make_audio_decoder(params, &Default::default())
            {
                decoders.insert(track.id, decoder);
            }
        }
    }

    for _ in 0..MAX_PACKETS {
        let packet = match reader.next_packet() {
            Ok(Some(packet)) => packet,
            _ => return,
        };
        if let Some(decoder) = decoders.get_mut(&packet.track_id) {
            if let Err(Error::ResetRequired) = decoder.decode(&packet) {
                decoder.reset();
            }
        }
    }
}
