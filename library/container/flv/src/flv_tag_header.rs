use bytesio::bytes_writer::BytesWriter;

use {
    super::{
        define,
        errors::{FlvDemuxerError, FlvMuxerError},
    },
    super::{Marshal, Unmarshal},
    bytes::BytesMut,
    bytesio::bytes_reader::BytesReader,
};

#[derive(Clone, Debug)]
pub struct AudioTagHeader {
    //1010 11 1 1
    /*
        SoundFormat: UB[4]
        0 = Linear PCM, platform endian
        1 = ADPCM
        2 = MP3
        3 = Linear PCM, little endian
        4 = Nellymoser 16-kHz mono
        5 = Nellymoser 8-kHz mono
        6 = Nellymoser
        7 = G.711 A-law logarithmic PCM
        8 = G.711 mu-law logarithmic PCM
        9 = reserved
        10 = AAC
        11 = Speex
        14 = MP3 8-Khz
        15 = Device-specific sound
        Formats 7, 8, 14, and 15 are reserved for internal use
        AAC is supported in Flash Player 9,0,115,0 and higher.
        Speex is supported in Flash Player 10 and higher.
    */
    pub sound_format: u8,
    /*
        SoundRate: UB[2]
        Sampling rate
        0 = 5.5-kHz For AAC: always 3
        1 = 11-kHz
        2 = 22-kHz
        3 = 44-kHz
    */
    pub sound_rate: u8,
    /*
        SoundSize: UB[1]
        0 = snd8Bit
        1 = snd16Bit
        Size of each sample.
        This parameter only pertains to uncompressed formats.
        Compressed formats always decode to 16 bits internally
    */
    pub sound_size: u8,
    /*
        SoundType: UB[1]
        0 = sndMono
        1 = sndStereo
        Mono or stereo sound For Nellymoser: always 0
        For AAC: always 1
    */
    pub sound_type: u8,

    /*
        0: AAC sequence header
        1: AAC raw
    */
    pub aac_packet_type: u8,
}

impl AudioTagHeader {
    pub fn defalut() -> Self {
        AudioTagHeader {
            sound_format: 0,
            sound_rate: 0,
            sound_size: 0,
            sound_type: 0,
            aac_packet_type: 0,
        }
    }
}

impl Unmarshal<&mut BytesReader, Result<Self, FlvDemuxerError>> for AudioTagHeader {
    fn unmarshal(reader: &mut BytesReader) -> Result<Self, FlvDemuxerError>
    where
        Self: Sized,
    {
        let mut tag_header = AudioTagHeader::defalut();

        let flags = reader.read_u8()?;
        tag_header.sound_format = flags >> 4;
        tag_header.sound_rate = (flags >> 2) & 0x03;
        tag_header.sound_size = (flags >> 1) & 0x01;
        tag_header.sound_type = flags & 0x01;

        if tag_header.sound_format == define::SoundFormat::AAC as u8 {
            tag_header.aac_packet_type = reader.read_u8()?;
        }

        Ok(tag_header)
    }
}

impl Marshal<Result<BytesMut, FlvMuxerError>> for AudioTagHeader {
    fn marshal(&self) -> Result<BytesMut, FlvMuxerError> {
        let mut writer = BytesWriter::default();

        let byte_1st =
            self.sound_format << 4 | self.sound_rate << 2 | self.sound_size << 1 | self.sound_type;
        writer.write_u8(byte_1st)?;

        if self.sound_format == define::SoundFormat::AAC as u8 {
            writer.write_u8(self.aac_packet_type)?;
        }

        Ok(writer.extract_current_bytes())
    }
}

const ENHANCED_VIDEO_TAG_HEADER: u8 = 0x80;
const VIDEO_FRAME_TYPE_MASK: u8 = 0x70;
const VIDEO_PACKET_TYPE_MASK: u8 = 0x0f;

#[derive(Clone, Debug)]
pub struct VideoTagHeader {
    /*
        1: keyframe (for AVC, a seekable frame)
        2: inter frame (for AVC, a non- seekable frame)
        3: disposable inter frame (H.263 only)
        4: generated keyframe (reserved for server use only)
        5: video info/command frame
    */
    pub frame_type: u8,
    /*
        1: JPEG (currently unused)
        2: Sorenson H.263
        3: Screen video
        4: On2 VP6
        5: On2 VP6 with alpha channel
        6: Screen video version 2
        7: AVC
        12: HEVC
    */
    pub codec_id: u8,
    pub is_enhanced: bool,
    pub video_packet_type: u8,
    pub fourcc: Option<[u8; 4]>,
    /*
        0: AVC sequence header
        1: AVC NALU
        2: AVC end of sequence (lower level NALU sequence ender is not required or supported)
    */
    pub avc_packet_type: u8,
    pub composition_time: i32,
}

impl VideoTagHeader {
    pub fn defalut() -> Self {
        VideoTagHeader {
            frame_type: 0,
            codec_id: 0,
            is_enhanced: false,
            video_packet_type: 0,
            fourcc: None,
            avc_packet_type: 0,
            composition_time: 0,
        }
    }
}

impl Unmarshal<&mut BytesReader, Result<Self, FlvDemuxerError>> for VideoTagHeader {
    fn unmarshal(reader: &mut BytesReader) -> Result<Self, FlvDemuxerError>
    where
        Self: Sized,
    {
        let mut tag_header = VideoTagHeader::defalut();

        let flags = reader.read_u8()?;

        if flags & ENHANCED_VIDEO_TAG_HEADER != 0 {
            tag_header.is_enhanced = true;
            tag_header.frame_type = (flags & VIDEO_FRAME_TYPE_MASK) >> 4;
            tag_header.video_packet_type = flags & VIDEO_PACKET_TYPE_MASK;
            tag_header.avc_packet_type = tag_header.video_packet_type;

            let fourcc = reader.read_bytes(4)?;
            let fourcc = [fourcc[0], fourcc[1], fourcc[2], fourcc[3]];
            tag_header.codec_id = match fourcc {
                define::fourcc::AVC1 | define::fourcc::AVC3 => define::AvcCodecId::H264 as u8,
                define::fourcc::HEV1 | define::fourcc::HVC1 => define::AvcCodecId::HEVC as u8,
                _ => define::AvcCodecId::UNKNOWN as u8,
            };
            tag_header.fourcc = Some(fourcc);

            if tag_header.video_packet_type == define::enhanced_video_packet_type::CODED_FRAMES {
                tag_header.composition_time = read_i24(reader)?;
            }

            return Ok(tag_header);
        }

        tag_header.frame_type = flags >> 4;
        tag_header.codec_id = flags & 0x0f;

        if tag_header.codec_id == define::AvcCodecId::H264 as u8
            || tag_header.codec_id == define::AvcCodecId::HEVC as u8
        {
            tag_header.avc_packet_type = reader.read_u8()?;
            tag_header.video_packet_type = tag_header.avc_packet_type;
            tag_header.composition_time = 0;

            //bigend 3bytes
            tag_header.composition_time = read_i24(reader)?;
        }

        Ok(tag_header)
    }
}

impl Marshal<Result<BytesMut, FlvMuxerError>> for VideoTagHeader {
    fn marshal(&self) -> Result<BytesMut, FlvMuxerError> {
        let mut writer = BytesWriter::default();

        if self.is_enhanced {
            let byte_1st =
                ENHANCED_VIDEO_TAG_HEADER | (self.frame_type << 4) | self.video_packet_type;
            writer.write_u8(byte_1st)?;
            if let Some(fourcc) = self.fourcc {
                writer.write(&fourcc)?;
            }
            if self.video_packet_type == define::enhanced_video_packet_type::CODED_FRAMES {
                write_i24(&mut writer, self.composition_time)?;
            }

            return Ok(writer.extract_current_bytes());
        }

        let byte_1st = self.frame_type << 4 | self.codec_id;
        writer.write_u8(byte_1st)?;

        if self.codec_id == define::AvcCodecId::H264 as u8
            || self.codec_id == define::AvcCodecId::HEVC as u8
        {
            writer.write_u8(self.avc_packet_type)?;
            write_i24(&mut writer, self.composition_time)?;
        }

        Ok(writer.extract_current_bytes())
    }
}

fn read_i24(reader: &mut BytesReader) -> Result<i32, FlvDemuxerError> {
    let mut value = 0;
    for _ in 0..3 {
        value = (value << 8) + reader.read_u8()? as i32;
    }
    if value & (1 << 23) != 0 {
        value |= 0xff_ff << 23;
    }
    Ok(value)
}

fn write_i24(writer: &mut BytesWriter, value: i32) -> Result<(), FlvMuxerError> {
    writer.write_u8(((value >> 16) & 0xff) as u8)?;
    writer.write_u8(((value >> 8) & 0xff) as u8)?;
    writer.write_u8((value & 0xff) as u8)?;
    Ok(())
}

pub fn normalize_legacy_hevc_video_tag(data: BytesMut) -> BytesMut {
    if data.len() < 5 {
        return data;
    }

    let flags = data[0];
    if flags & ENHANCED_VIDEO_TAG_HEADER != 0
        || flags & VIDEO_PACKET_TYPE_MASK != define::AvcCodecId::HEVC as u8
    {
        return data;
    }

    let frame_type = flags >> 4;
    let packet_type = data[1];
    let enhanced_packet_type = match packet_type {
        define::avc_packet_type::AVC_SEQHDR => define::enhanced_video_packet_type::SEQUENCE_START,
        define::avc_packet_type::AVC_NALU => define::enhanced_video_packet_type::CODED_FRAMES,
        define::avc_packet_type::AVC_EOS => define::enhanced_video_packet_type::SEQUENCE_END,
        value => value & VIDEO_PACKET_TYPE_MASK,
    };

    let mut output = BytesMut::with_capacity(data.len() + 3);
    output
        .extend_from_slice(&[ENHANCED_VIDEO_TAG_HEADER | (frame_type << 4) | enhanced_packet_type]);
    output.extend_from_slice(&define::fourcc::HVC1);

    match packet_type {
        define::avc_packet_type::AVC_SEQHDR | define::avc_packet_type::AVC_EOS => {
            output.extend_from_slice(&data[5..]);
        }
        define::avc_packet_type::AVC_NALU => {
            output.extend_from_slice(&data[2..]);
        }
        _ => {
            output.extend_from_slice(&data[2..]);
        }
    }

    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_legacy_hevc_sequence_header_to_enhanced_hvc1() {
        let input = BytesMut::from(&b"\x1c\x00\x00\x00\x00\x01\x02"[..]);
        let output = normalize_legacy_hevc_video_tag(input);

        assert_eq!(&output[..], &b"\x90hvc1\x01\x02"[..]);
    }

    #[test]
    fn normalizes_legacy_hevc_coded_frame_to_enhanced_hvc1() {
        let input = BytesMut::from(&b"\x2c\x01\x00\x00\x05\x00\x00\x00\x02\xab\xcd"[..]);
        let output = normalize_legacy_hevc_video_tag(input);

        assert_eq!(
            &output[..],
            &b"\xa1hvc1\x00\x00\x05\x00\x00\x00\x02\xab\xcd"[..]
        );
    }

    #[test]
    fn parses_enhanced_hvc1_coded_frame() {
        let mut reader = BytesReader::new(BytesMut::from(&b"\xa1hvc1\x00\x00\x05"[..]));
        let header = VideoTagHeader::unmarshal(&mut reader).unwrap();

        assert!(header.is_enhanced);
        assert_eq!(header.frame_type, define::frame_type::INTER_FRAME);
        assert_eq!(header.codec_id, define::AvcCodecId::HEVC as u8);
        assert_eq!(
            header.video_packet_type,
            define::enhanced_video_packet_type::CODED_FRAMES
        );
        assert_eq!(header.composition_time, 5);
    }
}
